// Verify the two simultaneous loopback broadcasts against the local MP4.
// This does not check a hosted channel or prove that a viewer heard a reply.
import assert from "node:assert/strict";
import {execFileSync} from "node:child_process";
import {readFileSync, readdirSync} from "node:fs";
import {join} from "node:path";

assert.equal(process.argv.length, 3);
const dir = join(process.argv[2], "audience-dual");
const test = JSON.parse(readFileSync(join(dir, "verified.json"), "utf8"));
assert.equal(test.version, readFileSync("Cargo.toml", "utf8").match(/^version = "([0-9.]+)"/m)[1]);
assert.equal(test.contract, "loopback");
assert.deepEqual(test.events.map(e => [e.number, e.target, e.state, e.approved]), [
    [1, 1, "rejected", false], [2, 2, "cancelled", false], [3, 1, "finished", true]
]);
assert.ok(test.late_removal_isolated && test.one_authorization_revoked_while_other_in_review);
assert.ok(Number.isSafeInteger(test.speech_at) && test.speech_at > 48000);
const review = test.controlled_replay;
assert.ok(test.wrong_source_refused);
assert.equal(test.programme.start_sample_48k, test.speech_at);
assert.ok(Number.isSafeInteger(test.programme.samples) && test.programme.samples > 0);
assert.equal(review.number, 3);
assert.equal(review.connection, test.connections[0]);
assert.equal(review.destination, "output-1");
assert.equal(review.receiver, "controlled_receiver");
assert.equal(review.position_ms, Math.floor(test.speech_at / 48));
assert.equal(review.reply, "complete");
assert.ok(review.picture && review.has_evidence && review.loopback);
assert.ok(!("evidence_sha256" in review) && !("request_id" in review));
assert.deepEqual(test.review_totals, {
    selections: 3, completed_approved: 1, controlled_reviewed: 1,
    platform_reviewed: 0, platform_picture_and_full_reply: 0
});

const tool = name => join(process.env.FFMPEG_BIN ?? "", name + (process.platform === "win32" ? ".exe" : ""));
const options = {windowsHide: true, maxBuffer: 32 * 1024 * 1024, timeout: 90000};
function inspect(name, track, width, height) {
    const path = join(dir, name);
    const {streams, packets} = JSON.parse(execFileSync(tool("ffprobe"), [
        "-v", "error", "-show_streams", "-show_packets", "-show_data_hash", "sha256",
        "-show_entries", "stream=codec_name,width,height,sample_rate,channels:packet=codec_type,pts_time,dts_time,flags,data_hash",
        "-of", "json", path
    ], options));
    const video = streams.find(s => s.codec_name === "h264");
    const audio = streams.find(s => s.codec_name === "aac");
    assert.deepEqual([video.width, video.height, Number(audio.sample_rate), audio.channels], [width, height, 48000, 1]);
    const frames = packets.filter(p => p.codec_type === "video");
    const sound = packets.filter(p => p.codec_type === "audio");
    assert.equal(frames.length, test[track].frames);
    assert.ok(frames[0].flags.includes("K") && sound.length > 50);
    for (const [items, step] of [[frames, 1/25], [sound, 1024/48000]]) {
        for (const [i, p] of items.entries()) {
            assert.match(p.data_hash, /^SHA256:[0-9a-f]{64}$/i);
            assert.ok(Math.abs(Number(p.dts_time) - i * step) <= 0.0011, track + " decoding timeline " + i);
            assert.ok(Math.abs(Number(p.pts_time) - i * step) <= 0.0011, track + " presentation timeline " + i);
        }
    }
    const pcm = execFileSync(tool("ffmpeg"), [
        "-nostdin", "-v", "error", "-xerror", "-i", path, "-map", "0:a:0", "-f", "s16le", "-",
        "-map", "0:v:0", "-f", "null", "-"
    ], options);
    let onset = -1, peak = 0;
    for (let i = 0; i < pcm.length; i += 2) {
        const v = Math.abs(pcm.readInt16LE(i));
        if (v > 32 && onset < 0) onset = i / 2;
        peak = Math.max(peak, v);
    }
    assert.ok(peak > 650 && test[track].preapproval_peak <= 2);
    assert.ok(Math.abs(onset - test.speech_at) <= 4800, track + " onset relative to cue " + (onset - test.speech_at));
    return {frames, sound, pcm, onset};
}

const mp4 = readdirSync(dir).filter(n => n.endsWith(".mp4"));
assert.equal(mp4.length, 1);
const local = inspect(mp4[0], "recording", 1280, 720);
const end = test.speech_at + test.programme.samples;
assert.ok(end > local.onset && end <= local.pcm.length / 2 + 1024);
const wide = inspect("youtube.flv", "wide", 1280, 720);
const tall = inspect("twitch.flv", "tall", 720, 1280);
function match(source, copy) {
    assert.equal(source.length, copy.length);
    assert.ok(source.every((p, i) => p.data_hash === copy[i].data_hash));
    return copy.length;
}
for (const output of [wide, tall]) {
    assert.equal(output.frames.length, local.frames.length);
    assert.ok(output.pcm.equals(local.pcm), "decoded speech differs");
}
console.log(JSON.stringify({
    version: test.version, decoded_files: 3, wide_packets_matched: match(local.frames, wide.frames),
    tall_frames: tall.frames.length, aac_packets_matched: [match(local.sound, wide.sound), match(local.sound, tall.sound)],
    identical_pcm_samples: local.pcm.length / 2, onset_sample: local.onset,
    onset_minus_cue_ms: (local.onset - test.speech_at) / 48
}));
