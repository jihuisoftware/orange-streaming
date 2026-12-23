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
            encoding:"utf8", env:{...process.env,GITHUB_STEP_SUMMARY:""}
        });
        assert.ifError(run.error);
        const [line] = run.stdout.split(/\r?\n/);
        assert.ok(line.startsWith("Trial measurements "));
        return {status:run.status, summary:JSON.parse(line.slice("Trial measurements ".length)),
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
    assert.ok(!result.log.includes(example.issue));
    const early = report({version, os:example.os, arch:example.arch, passed:false, issue:example.issue});
    assert.equal(early.summary.mean_fps,null);
    assert.equal(early.summary.sample_count,0);
    assert.equal(early.status,1);
    assert.ok(!early.log.includes(example.issue));
});
