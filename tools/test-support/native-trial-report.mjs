// Only publish measurements from the built-in device-free programme.
import { readFileSync, appendFileSync } from "node:fs";
import assert from "node:assert/strict";

assert.equal(process.argv.length, 3);
const data = JSON.parse(readFileSync(process.argv[2], "utf8"));
const version = readFileSync("Cargo.toml","utf8").match(/^version = "([0-9.]+)"/m)[1];
assert.equal(data.version, version);
assert.equal(data.os, {darwin:"macos",win32:"windows"}[process.platform]);
assert.equal(data.arch, {arm64:"aarch64",x64:"x86_64"}[process.arch]);
// Report only selected numbers. A failed trial may not even have reached
// encoding, so don't assume its full success schema or print raw errors.
const numeric=v=>Number.isFinite(v) && v>=0 ? v : null;
const fps=Array.isArray(data.fps_samples)?data.fps_samples.map(numeric):[];
const work=Object.fromEntries(
    ["frames","over_budget","peak_us","inputs_us","composition_us","publish_us"]
        .map(key=>[key,numeric(data.frame_work?.[key])])
);
const measurements={
    mean_fps:numeric(data.mean_fps),fps_samples:fps.slice(0,40),sample_count:fps.length,
    recording_ms:numeric(data.recording_ms),capture_wall_ms:numeric(data.capture_wall_ms),
    preview_pictures:numeric(data.preview_pictures),last_preview_sample:numeric(data.last_preview_sample),
    pairs:Array.isArray(data.sync?.pairs)?data.sync.pairs.length:null,
    missing:numeric(data.sync?.missing),abs_p95_ms:numeric(data.sync?.abs_p95_ms),
    max_write_ms:numeric(data.max_write_ms),peak_queued_bytes:numeric(data.peak_queued_bytes),frame_work:work
};
console.log("Trial measurements " + JSON.stringify(measurements));
assert.equal(data.source, "synthetic_bars_tone");
assert.equal(data.target_count, 0);
assert.equal(data.canvas, "landscape");
assert.equal(data.video.rate, "fps25");
assert.equal(data.video.resolution, "p720");
assert.equal(data.passed, true);
assert.ok(fps.length >= 7 && fps.every(v=>v!==null));
assert.ok(Math.abs(fps.reduce((a,b)=>a+b,0)/fps.length-data.mean_fps)<1e-6);
assert.ok(Object.values(work).every(Number.isSafeInteger));
assert.ok(work.frames > 0 && work.over_budget <= work.frames && work.peak_us > 0);
assert.ok(Number.isSafeInteger(data.last_preview_sample) && data.last_preview_sample >= 8*48000);
assert.equal(data.sync.truncated, false);
assert.equal(data.sync.missing, 0);
assert.ok(data.sync.pairs.length >= 9);
assert.ok(Number.isFinite(data.sync.abs_p95_ms) && data.sync.abs_p95_ms >= 0 && data.sync.abs_p95_ms <= 100);
assert.ok(Number.isFinite(data.mean_fps) && data.mean_fps >= 23.75);
assert.ok(Number.isInteger(data.recording_ms) && Math.abs(data.recording_ms - 10000) <= 1000);
assert.ok(Number.isInteger(data.preview_pictures) && data.preview_pictures >= 5);
const summary = {
    version, os:data.os, arch:data.arch, recording_ms:data.recording_ms, mean_fps:+data.mean_fps.toFixed(2),
    previews:data.preview_pictures, pairs:data.sync.pairs.length, abs_p95_ms:data.sync.abs_p95_ms
};
console.log("Synthetic 720p25 " + JSON.stringify(summary));
if (process.env.GITHUB_STEP_SUMMARY) {
    appendFileSync(process.env.GITHUB_STEP_SUMMARY,
        "### Synthetic 720p25 · " + data.os + "/" + data.arch + "\n\n" +
        summary.recording_ms + " ms · " + summary.mean_fps + " fps · " +
        summary.pairs + " AV pairs · absolute P95 " + summary.abs_p95_ms + " ms\n");
}
