// Only publish measurements from the built-in device-free programme.
import { readFileSync, appendFileSync } from "node:fs";
import assert from "node:assert/strict";

assert.equal(process.argv.length, 3);
// Avoid leaking file paths, partial JSON or invalid metadata through a
// parser exception or a raw assertion in a public build log.
let data;
try {
    data = JSON.parse(readFileSync(process.argv[2], "utf8"));
} catch {
    throw Error("Could not read the native trial report");
}
const version = readFileSync("Cargo.toml","utf8").match(/^version = "([0-9.]+)"/m)[1];
const os = {darwin:"macos", win32:"windows"}[process.platform];
const arch = {arm64:"aarch64", x64:"x86_64"}[process.arch];
assert.ok(os && arch && data?.version === version && data.os === os && data.arch === arch,
    "Native report version or host mismatch");
// Report only selected numbers. A failed trial may not even have reached
// encoding, so don't assume its full success schema or print raw errors.
const numeric=v=>Number.isFinite(v) && v>=0 ? v : null;
const fps=Array.isArray(data.fps_samples)?data.fps_samples.map(numeric):[];
const work=Object.fromEntries(
    ["frames","over_budget","peak_us","inputs_us","composition_us","publish_us"]
        .map(key=>[key,numeric(data.frame_work?.[key])])
);
// Older workers supply only cumulative timing. Forward a single validated
// frame and no raw settings, strings or unrelated report fields.
const peakKeys=["frame","inputs_us","composition_us","publish_us"];
const candidate=Object.fromEntries(peakKeys.map(k=>[k,numeric(data.peak_frame?.[k])]));
const stages=peakKeys.slice(1);
const sum=stages.reduce((v,k)=>v+candidate[k],0);
const peak=Object.values(candidate).every(Number.isSafeInteger) &&
    Object.values(work).every(Number.isSafeInteger) && candidate.frame<work.frames &&
    stages.every(k=>candidate[k]<=work[k]) && Number.isSafeInteger(sum) &&
    sum<=work.peak_us && work.peak_us-sum<=2 ? candidate : null;
const peakLine=peak ? "Slowest frame #" + peak.frame + " in ms for inputs " +
    (peak.inputs_us/1000).toFixed(3) + ", composition " + (peak.composition_us/1000).toFixed(3) +
    ", publish " + (peak.publish_us/1000).toFixed(3) + "." :
    "The stage breakdown of the slowest frame is unavailable.";
const measurements={
    mean_fps:numeric(data.mean_fps),fps_samples:fps.slice(0,40),sample_count:fps.length,
    recording_ms:numeric(data.recording_ms),capture_wall_ms:numeric(data.capture_wall_ms),
    preview_pictures:numeric(data.preview_pictures),last_preview_sample:numeric(data.last_preview_sample),
    pairs:Array.isArray(data.sync?.pairs)?data.sync.pairs.length:null,
    missing:numeric(data.sync?.missing),abs_p95_ms:numeric(data.sync?.abs_p95_ms),
    max_write_ms:numeric(data.max_write_ms),peak_queued_bytes:numeric(data.peak_queued_bytes),frame_work:work,peak_frame:peak
};
console.log("Trial measurements " + JSON.stringify(measurements));

const failures = [];
const requireCheck = (ok, reason) => { if (!ok) failures.push(reason); };
requireCheck(data.source === "synthetic_bars_tone" && data.target_count === 0 &&
    data.canvas === "landscape" && data.video?.rate === "fps25" && data.video?.resolution === "p720",
    "Unexpected input or output settings");
requireCheck(data.passed === true, "Native application did not report success");
requireCheck(data.peak_frame == null || peak !== null, "Inconsistent peak frame timing");
const samplesValid = fps.length >= 7 && fps.every(v => v !== null);
requireCheck(samplesValid, "Expected at least seven valid frame rate samples");
if (samplesValid) {
    const mean = fps.reduce((sum, v) => sum + v, 0) / fps.length;
    requireCheck(Number.isFinite(data.mean_fps) && Math.abs(mean - data.mean_fps) < 1e-6,
        "Mean frame rate disagrees with the samples");
}
requireCheck(Number.isFinite(data.mean_fps) && data.mean_fps >= 23.75, "Mean frame rate below 23.75 fps or missing");
requireCheck(Object.values(work).every(Number.isSafeInteger) && work.frames > 0 &&
    work.over_budget <= work.frames && work.peak_us > 0, "Missing or inconsistent frame work counters");
requireCheck(Number.isSafeInteger(data.last_preview_sample) && data.last_preview_sample >= 8*48000 &&
    Number.isInteger(data.preview_pictures) && data.preview_pictures >= 5, "Insufficient preview coverage");
requireCheck(data.sync?.truncated === false && data.sync.missing === 0 && measurements.pairs >= 9,
    "Expected at least nine complete audio and video pairs with no missing markers");
requireCheck(measurements.abs_p95_ms !== null && measurements.abs_p95_ms <= 100,
    "Absolute P95 timing error above 100 ms or missing");
requireCheck(Number.isInteger(data.recording_ms) && Math.abs(data.recording_ms - 10000) <= 1000,
    "Recording duration outside 9 to 11 seconds");

if (failures.length) {
    const valid = fps.filter(v => v !== null);
    const averageMs = total => work.frames > 0 && Number.isSafeInteger(total)
        ? total / work.frames / 1000 : null;
    const diagnostic = {
        failures,
        lowest_sample_fps: valid.length ? valid.reduce((low,v) => Math.min(low, v)) : null,
        frame_budget_ms: 40,
        stage_means_ms: {
            inputs: averageMs(work.inputs_us),
            composition: averageMs(work.composition_us),
            publish: averageMs(work.publish_us)
        }
    };
    console.error("Native trial failed " + JSON.stringify(diagnostic));
    if (process.env.GITHUB_STEP_SUMMARY) {
        const format = n => Number.isFinite(n) ? n.toFixed(3) : "unknown";
        const ms = diagnostic.stage_means_ms;
        appendFileSync(process.env.GITHUB_STEP_SUMMARY, [
            "### Failed 720p25 trial · " + os + "/" + arch, "",
            ...failures.map(reason => "- " + reason), "",
            "Mean " + format(measurements.mean_fps) + " fps, minimum sample " + format(diagnostic.lowest_sample_fps) + " fps.",
            (work.over_budget ?? "Unknown") + " of " + (work.frames ?? "unknown") +
                " frames exceeded 40 ms. Peak total work " + format(work.peak_us === null ? null : work.peak_us / 1000) + " ms.",
            "Mean time per frame in ms for inputs " + format(ms.inputs) + ", composition " +
                format(ms.composition) + ", publish " + format(ms.publish) + ".",
            peakLine, ""
        ].join("\n"));
    }
    process.exitCode = 1;
} else {
    const summary = {
        version, os:data.os, arch:data.arch, recording_ms:data.recording_ms, mean_fps:+data.mean_fps.toFixed(2),
        previews:data.preview_pictures, pairs:data.sync.pairs.length, abs_p95_ms:data.sync.abs_p95_ms
    };
    console.log("Synthetic 720p25 " + JSON.stringify(summary));
    if (process.env.GITHUB_STEP_SUMMARY) {
        appendFileSync(process.env.GITHUB_STEP_SUMMARY,
            "### Synthetic 720p25 · " + data.os + "/" + data.arch + "\n\n" +
            summary.recording_ms + " ms · " + summary.mean_fps + " fps · " +
            summary.pairs + " AV pairs · absolute P95 " + summary.abs_p95_ms + " ms\n\n" + peakLine + "\n");
    }
}
