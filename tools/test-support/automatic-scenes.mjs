// Independent media check for the automatic scene switching fixtures.
// No public platform, user recording, room identifiers or credentials.
import assert from "node:assert/strict";
import {execFileSync} from "node:child_process";
import {join} from "node:path";
import {readFileSync, readdirSync} from "node:fs";

const trimmed = process.argv[3] === "--trim";
assert.equal(process.argv.length, trimmed ? 4 : 3);
const root = process.argv[2];
const version = readFileSync("Cargo.toml","utf8").match(/^version = "([0-9.]+)"/m)[1];
const tool = name => join(process.env.FFMPEG_BIN ?? "", name + (process.platform === "win32" ? ".exe" : ""));
const options = {windowsHide:true, maxBuffer:16*1024*1024, timeout:90000};
const times = [25,30].map(fps => {
    const dir = join(root, (trimmed ? "trim-" : "auto-")+fps);
    const data = JSON.parse(readFileSync(join(dir,"verified.json"), "utf8"));
    assert.equal(data.version, version);
    assert.equal(data.fps, fps);
    assert.ok(data.background && data.same_connections);
    assert.deepEqual(data.skipped_frames,[0,0]);
    assert.deepEqual(data.events.map(e=>e.phase), ["armed","triggered","applied","armed","triggered","applied"]);
    const [a,b,c,d,e,f] = data.events;
    assert.deepEqual([a.target,d.target,a.trigger.kind,d.trigger.kind],[5,2,"after","media_end"]);
    assert.equal(a.trigger.seconds,3);
    assert.equal(d.trigger.layer,1);
    assert.equal(b.sample_48k-a.sample_48k,144000);
    assert.deepEqual(c.transition,{effect:"dissolve",duration_ms:400});
    assert.deepEqual(f.transition,{effect:"cut",duration_ms:0});
    assert.equal(c.sample_48k-b.sample_48k,19200);
    assert.equal(e.sample_48k,f.sample_48k);
    const step = 48000/fps;
    if (trimmed) {
        assert.equal(data.file_samples,231840);
        assert.deepEqual(data.trim,{start_ms:500,end_ms:3795});
        assert.equal(data.media_samples,(data.trim.end_ms-data.trim.start_ms)*48);
    } else {
        assert.equal(data.media_samples,231840);
    }
    const end = Math.ceil((data.resume_anchor + data.media_samples)/step)*step;
    assert.equal(end,data.expected_switch_48k);
    assert.equal(end,e.sample_48k);
    const start = b.sample_48k;
    const pause = start + data.held_position + step;
    const resume = data.resume_anchor + data.held_position + step;
    assert.ok(pause>start+24000 && pause<=d.sample_48k && resume-pause>=48000);
    assert.ok(start%step===0 && end%step===0);

    function inspect(filename,portrait) {
        const path=join(dir, filename);
        const {streams,packets}=JSON.parse(execFileSync(tool("ffprobe"),[
            "-v","error","-show_streams","-show_packets","-show_data_hash","sha256","-show_entries",
            "stream=codec_name,width,height,sample_rate,channels:packet=codec_type,pts_time,dts_time,flags,data_hash",
            "-of","json",path
        ],options));
        const picture=streams.find(s=>s.codec_name==="h264"), sound=streams.find(s=>s.codec_name==="aac");
        assert.deepEqual([picture.width,picture.height],portrait?[720,1280]:[1280,720]);
        assert.deepEqual([+sound.sample_rate,sound.channels],[48000,1]);
        const video=packets.filter(p=>p.codec_type==="video");
        const audio=packets.filter(p=>p.codec_type==="audio");
        assert.ok(video[0].flags.includes("K"));
        for(const [track,interval] of [[video,1/fps],[audio,1024/48000]]){
            for (const [i,p] of track.entries()) {
                assert.match(p.data_hash,/^SHA256:[a-f0-9]{64}$/i);
                for(const stamp of [p.pts_time,p.dts_time]){
                    assert.ok(Math.abs(+stamp-i*interval)<0.0011,"unexpected timestamp at packet "+i);
                }
            }
        }
        const decode=args=>execFileSync(tool("ffmpeg"),["-nostdin","-v","error","-xerror","-i",path,...args,"-"],options);
        const rgb=decode(["-an","-vf","scale=8:8:flags=area","-fps_mode","passthrough","-pix_fmt","rgb24","-f","rawvideo"]);
        assert.equal(rgb.length,video.length*192);
        assert.ok(video.length*step>end+48000);
        // Inspect every frame, including the first and last dissolve samples.
        let maxError=0;
        for(let i=0;i<video.length;i++){
            const sample=i*step;
            const mix=Math.min(1,Math.max(0,(sample-start)/19200));
            const expected=sample>=end?[15,215,30]:[215-200*mix,30+5*mix,15+200*mix];
            const actual=Array.from(rgb.subarray(i*192+108,i*192+111));
            const error=Math.max(...actual.map((v,k)=>Math.abs(v-expected[k])));
            assert.ok(error<=18,"frame "+i+" at "+fps+" fps, expected "+expected+", got "+actual);
            maxError=Math.max(maxError,error);
        }
        const pcm=decode(["-vn","-f","s16le"]);
        assert.ok(pcm.length/2>end+48000);
        let first=-1,last=-1;
        const peak=(from,to)=>{
            let high=0;
            for(let i=from;i<to;i++)high=Math.max(high,Math.abs(pcm.readInt16LE(2*i)));
            return high;
        };
        for(let i=0;i<pcm.length/2;i++)if(Math.abs(pcm.readInt16LE(2*i))>48){
            if(first<0)first=i;
            last=i;
        }
        const silence=[peak(0,start-4800),peak(pause+7200,resume-4800),peak(end+7200,pcm.length/2)];
        const playing=[peak(start+15000,pause),peak(resume+7200,end-2400)];
        assert.ok(silence.every(n=>n<4) && playing.every(n=>n>500),"incorrect media routing");
        assert.ok(Math.abs(first-start)<=4800 && Math.abs(last-end)<=4800,"audible boundaries "+[first-start,last-end]);
        return {video,audio,pcm,summary:{video:video.length,audio:audio.length,
            max_colour_error:Math.round(maxError*100)/100, silence_peaks:silence, signal_peaks:playing,
            first_audio_offset_samples:first-start,last_audio_offset_samples:last-end}};
    }
    const movies=readdirSync(dir).filter(n=>n.endsWith(".mp4"));
    assert.equal(movies.length,1);
    const recording=inspect(movies[0],false), wide=inspect("wide.flv",false), tall=inspect("tall.flv",true);
    const same=(l,r)=>l.length===r.length && l.every((p,i)=>p.data_hash===r[i].data_hash);
    assert.ok(same(recording.video,wide.video));
    for (const receiver of [wide,tall]) {
        assert.equal(recording.video.length,receiver.video.length);
        assert.ok(same(recording.audio,receiver.audio));
        assert.ok(recording.pcm.equals(receiver.pcm));
    }
    return {fps,dissolve_frame:start/step,dissolve_frames:19200/step,
        ...(trimmed ? {trim:data.trim,file_samples:data.file_samples,media_samples:data.media_samples} : {}),
        media_end_frame:end/step, pause_samples:resume-pause,
        recording:recording.summary, wide:wide.summary,tall:tall.summary,
        matched_pcm_samples:recording.pcm.length/2,matched_wide_video_packets:wide.video.length};
});
console.log(JSON.stringify({version,decoded_files:6,automatic_takes:times}));
