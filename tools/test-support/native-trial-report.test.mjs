import { test } from "node:test";
import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import { mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";

const version = readFileSync("Cargo.toml", "utf8").match(/^version = "([0-9.]+)"/m)[1];
function fixture() {
    return {
        version, os: {darwin:"macos",win32:"windows"}[process.platform],
        arch: {arm64:"aarch64",x64:"x86_64"}[process.arch],
        source:"synthetic_bars_tone", target_count:0, canvas:"landscape",
        video:{rate:"fps25",resolution:"p720"}, passed:true,
        sync:{truncated:false, missing:0, pairs:Array(9).fill({}), abs_p95_ms:0},
        fps_samples:Array(7).fill(23.75), mean_fps:23.75, recording_ms:10000,
        preview_pictures:44, last_preview_sample:432000,
        frame_work:{frames:226, over_budget:9, peak_us:58000, inputs_us:4300, composition_us:20000, publish_us:66500},
    };
}
function report(input) {
    const dir = mkdtempSync(join(tmpdir(),"orange-trial-report-"));
    try {
        const file = join(dir,"report.json");
        writeFileSync(file, JSON.stringify(input), {flag:"wx"});
        const run = spawnSync(process.execPath, ["tools/test-support/native-trial-report.mjs", file], {
            encoding:"utf8", env:{...process.env,GITHUB_STEP_SUMMARY:join(dir,"summary.md")}
        });
        assert.ifError(run.error);
        const [line] = run.stdout.split(/\r?\n/);
        assert.ok(line.startsWith("Trial measurements "));
        return {status:run.status, markdown:readFileSync(join(dir,"summary.md"),"utf8"), summary:JSON.parse(line.slice("Trial measurements ".length)),
            successLine:run.stdout.includes("Synthetic 720p25 "), log:run.stdout+run.stderr};
    } finally {
        rmSync(dir,{recursive:true,force:true});
    }
}

test("preserve the seven-sample and 95 percent gates", () => {
    const ok = report(fixture());
    assert.equal(ok.status,0);
    assert.ok(ok.successLine);
    for (const changed of [
        {fps_samples:Array(6).fill(23.75)},
        {mean_fps:23.749, fps_samples:Array(7).fill(23.749)},
        {mean_fps:25}, {last_preview_sample:383999}, {frame_work:null},
        {frame_work:{...fixture().frame_work, over_budget:230}}
    ]) {
        const reject=report({...fixture(),...changed});
        assert.equal(reject.status,1);
        assert.equal(reject.successLine,false);
    }
});

test("failed reports expose numeric evidence but no raw issue, path or settings", () => {
    const example = fixture();
    example.passed=false;
    example.issue="sensitive-value";
    example.frame_work.filename=example.issue;
    example.fps_samples[2]=example.issue;
    const result = report(example);
    assert.equal(result.status,1);
    assert.equal(result.successLine,false);
    assert.equal(result.summary.sample_count,7);
    assert.equal(result.summary.fps_samples[2],null);
    assert.equal(result.summary.frame_work.over_budget,9);
    assert.ok(!result.log.includes(example.issue) && !result.markdown.includes(example.issue));
    const early = report({version, os:example.os, arch:example.arch, passed:false, issue:example.issue});
    assert.equal(early.summary.mean_fps,null);
    assert.equal(early.summary.sample_count,0);
    assert.equal(early.status,1);
    assert.ok(!early.log.includes(example.issue));
});

test("only forward the matching slowest frame and its three numeric stages", () => {
    const example=fixture();
    const peak={frame:185,inputs_us:4000,composition_us:12000,publish_us:41998};
    example.peak_frame={...peak,path:"hidden directory"};
    const ok=report(example);
    assert.equal(ok.status,0);
    assert.deepEqual(ok.summary.peak_frame,peak);
    assert.ok(!ok.log.includes("hidden directory"));
    assert.match(ok.markdown,/Slowest frame #185.*4\.000.*12\.000.*41\.998/);
    assert.match(report({...example,passed:false}).markdown,/Slowest frame #185/);
    for(const edit of [{frame:226},{inputs_us:3999},{publish_us:42001},{composition_us:"unknown"}]) {
        const invalid=report({...example,peak_frame:{...peak,...edit}});
        assert.equal(invalid.status,1);
        assert.equal(invalid.summary.peak_frame,null);
    }
});

test("preserve the Intel Mac slowdown as a failure with actionable, numeric diagnostics", () => {
    // Measurements from hosted job 160708315260. Use the fixture identity for this unit test.
    const input = fixture();
    input.passed = false;
    input.fps_samples = [17.466911129932075,25.03869639039591,23.946977488483164,23.130300894538077,
        24.96351460019959,23.971463075895446,19.006391899374407,25.617782556172987,24.035634115886793,25.03331033369062];
    input.mean_fps = 23.22109824845691;
    input.frame_work = {frames:240,over_budget:24,peak_us:248151,inputs_us:101832,composition_us:312791,publish_us:5408858};
    const result = report(input);
    assert.equal(result.status, 1);
    assert.ok(!result.successLine);
    assert.match(result.markdown, /23\.75 fps/);
    assert.match(result.markdown, /Mean 23\.221 fps, minimum sample 17\.467 fps/);
    assert.match(result.markdown, /24 of 240 frames exceeded 40 ms/);
    assert.match(result.markdown, /248\.151 ms/);
    assert.match(result.markdown, /publish 22\.537/);
});

test("do not print unexpected settings or substitute zero for missing measurements", () => {
    const data = fixture();
    data.source = "sensitive-source";
    data.video.rate = "sensitive-mode";
    data.frame_work = null;
    data.mean_fps = "sensitive-stat";
    data.sync = null;
    const result = report(data);
    assert.equal(result.status, 1);
    assert.ok(!result.successLine);
    assert.ok(!(result.markdown + result.log).includes("sensitive-"));
    assert.match(result.markdown, /Peak total work unknown ms/);
    assert.match(result.markdown, /publish unknown/);
});
