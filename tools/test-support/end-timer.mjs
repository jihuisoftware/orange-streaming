// Check locally generated proof only. No endpoint, account or source media
// path is written to the summary. Run from the project root.
import assert from "node:assert/strict";
import {execFileSync} from "node:child_process";
import {readFileSync, readdirSync} from "node:fs";
import {join} from "node:path";

const detachedOnly = process.argv[3] === "--detached";
assert.equal(process.argv.length, detachedOnly ? 4 : 3);
const home = process.argv[2];
const version = readFileSync("Cargo.toml", "utf8").match(/^version = "([0-9.]+)"/m)[1];
const options = {windowsHide:true, maxBuffer:16 * 1024 * 1024, timeout:60000};
const tool = name => join(process.env.FFMPEG_BIN ?? "", name + (process.platform === "win32" ? ".exe" : ""));
const local = dir => readdirSync(join(home, dir)).filter(n => n.endsWith(".mp4"));
function report(dir) {
    const data = JSON.parse(readFileSync(join(home, dir, "verified.json"), "utf8"));
    assert.equal(data.version, version);
    return data;
}

function read(dir, filename, portrait = false) {
    if (!filename) {
        const files = local(dir);
        assert.equal(files.length, 1);
        filename = files[0];
    }
    const path = join(home, dir, filename);
    const {streams, packets} = JSON.parse(execFileSync(tool("ffprobe"), [
        "-v","error","-show_packets","-show_streams","-show_data_hash","sha256","-show_entries",
        "stream=codec_name,width,height,channels,sample_rate:packet=codec_type,pts_time,dts_time,flags,data_hash",
        "-of","json",path
    ],options));
    const picture = streams.find(s => s.codec_name === "h264");
    const sound = streams.find(s => s.codec_name === "aac");
    assert.deepEqual([picture.width, picture.height], portrait ? [720,1280] : [1280,720]);
    assert.deepEqual([Number(sound.sample_rate), sound.channels],[48000,1]);
    const video = packets.filter(p => p.codec_type === "video");
    const audio = packets.filter(p => p.codec_type === "audio");
    assert.ok(video.length >= 35 && audio.length >= 60 && video[0].flags.includes("K"));
    for (const [track, step] of [[video,1/25],[audio,1024/48000]]) {
        for (const [i,p] of track.entries()) {
            assert.match(p.data_hash, /^SHA256:[a-f0-9]{64}$/i);
            for (const stamp of [p.dts_time, p.pts_time]) {
                assert.ok(Math.abs(Number(stamp)-i*step) < 0.0011, dir+" timestamp at packet "+i);
            }
        }
    }
    const pcm = execFileSync(tool("ffmpeg"), [
        "-v","error","-nostdin","-xerror","-i",path,
        "-map","0:v:0","-f","null","-","-map","0:a:0","-f","s16le","-"
    ],options);
    let peak=0;
    for(let i=0;i<pcm.length;i+=2) peak=Math.max(peak,Math.abs(pcm.readInt16LE(i)));
    assert.ok(peak>100,dir+" missing test audio");
    const endGap=Math.abs(video.length*40-pcm.length/96);
    assert.ok(endGap<=120,dir+" audio/video tail mismatch "+endGap);
    return {video, audio, measure:{frames:video.length, aac:audio.length, peak, end_gap_ms:endGap}};
}

function match(source, received) {
    assert.ok(source.length >= received.length);
    assert.ok(received.every((packet,i) => source[i].data_hash === packet.data_hash));
    return received.length;
}

function timer(dir, media, actions) {
    const data = report(dir);
    const {events,reason,last_interval_ms,segments} = data.journal;
    assert.equal(reason,"timer_stop");
    assert.deepEqual(events.map(e=>e.action.kind),actions);
    assert.equal(segments.length,1);
    assert.ok(Math.abs(segments[0] - (media.video.length-1)*40) <= 40);
    const armed = events.at(-2), end = events.at(-1);
    assert.equal(armed.revision,end.revision);
    assert.equal(end.elapsed_ms - armed.elapsed_ms,last_interval_ms);
    assert.equal(armed.action.seconds,6);
    assert.ok(last_interval_ms >= 5998 && last_interval_ms <= 6500);
    return data;
}

if (detachedOnly) console.log("Orange check > timer playback");
const recording=read("timed-dual");
const wide=read("timed-dual","wide.flv");
const tall=read("timed-dual","tall.flv",true);
const detached=timer("timed-dual",recording,["armed","cancelled","armed","elapsed"]);
assert.ok(detached.timer_expired_without_controller && detached.stale_rejected && detached.duplicate_rejected);
if (detachedOnly) console.log("Orange check > timer packet match");
for(const stream of [wide,tall]){
    assert.equal(stream.video.length,recording.video.length);
    assert.equal(stream.audio.length,recording.audio.length);
}
function remainingTrials() {
    const sender=read("timed-sender"), relay=read("timed-external");
    const paused=read("timed-paused"), manual=read("timer-cancel");
    assert.equal(local("timed-idle").length,0);
    const attached=timer("timed-external",relay,["armed","armed","elapsed"]);
    assert.ok(attached.waiting_ms >= 500 && attached.after_attach_ms < attached.before_detach_ms);
    const hold=timer("timed-paused",paused,["armed","elapsed"]);
    assert.equal(hold.deferred_connections,0);
    assert.ok(hold.paused_remaining_ms > 1000);
    assert.ok(hold.journal.segments[0] < hold.journal.last_interval_ms);
    const cancelled=report("timer-cancel");
    assert.equal(cancelled.reason,"operator_stop");
    assert.ok(cancelled.continued_ms > cancelled.armed_ms);
    assert.ok((manual.video.length-1)*40 > cancelled.armed_ms);
    return {
        sender:sender.measure, relay:relay.measure, paused:paused.measure, cancelled:manual.measure,
        relay_video_matched:match(sender.video,relay.video),
        relay_audio_matched:match(sender.audio,relay.audio)
    };
}

const shared = {
    version, detached:recording.measure, wide:wide.measure, tall:tall.measure,
    wide_video_matched:match(recording.video,wide.video),
    wide_audio_matched:match(recording.audio,wide.audio),
    tall_audio_matched:match(recording.audio,tall.audio)
};
if (detachedOnly) {
    console.log("Timer packet evidence " + JSON.stringify({
        ...shared, decoded_files:3, elapsed_ms:detached.journal.last_interval_ms
    }));
} else {
    console.log(JSON.stringify({...shared, decoded_files:7, ...remainingTrials()}));
}
