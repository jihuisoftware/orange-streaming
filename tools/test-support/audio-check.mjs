// Run the packaged, synthetic-only audio test. The CLI launches its own
// programme mixer and a shared capture process, without opening a device.
import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import { createHash } from "node:crypto";
import { audioSample, audioFailure } from "./audio-diagnostics.mjs";
import { mkdirSync,readFileSync,writeFileSync,statSync } from "node:fs";
import { dirname,join,resolve } from "node:path";

const [exe,dir,rounds="5"]=process.argv.slice(2);
if(!exe||!dir)throw Error("请提供工作台程序路径、新目录以及可选的轮数");
const n=Number(rounds);
assert.ok(Number.isInteger(n)&&n>=1&&n<=100);
const desktop=resolve(exe);
const worker=join(dirname(desktop),"orange-media-worker"+(process.platform==="win32"?".exe":""));
const digest=p=>createHash("sha256").update(readFileSync(p)).digest("hex");
const binaries={desktop:digest(desktop),worker:digest(worker)};
const root=resolve(dir);
mkdirSync(root);
let round=0,stage="launch",report=null;
try {
    const results=[];
    for(let i=0;i<n;i++){
        round=i+1;
        report=null;
        stage="launch";
        const path=join(root,"sound-"+(i+1)+".json");
        const run=spawnSync(desktop,["--check-audio",path],{timeout:35000,windowsHide:true,stdio:"ignore"});
        if(run.error)throw run.error;
        stage="report";
        assert.ok(statSync(path).size<=128*1024);
        const r=JSON.parse(readFileSync(path,"utf8"));
        report=r;
        stage="programme";
        console.log("Audio sample "+JSON.stringify(audioSample(round,r)));
        assert.equal(run.status,0,r.error??"自检异常退出");
        assert.equal(r.error,undefined);
        stage="routing";
        assert.equal(r.os,process.platform==="win32"?"windows":"macos");
        assert.equal(r.arch,process.arch==="arm64"?"aarch64":"x86_64");
        assert.match(r.version,/^\d+\.\d+\.\d+$/);
        if(i)assert.equal(r.version,results[0].version);
        assert.equal(r.source,"synthetic_counter");
        assert.equal(r.rate,48000);
        for(const k of ["shared","rejoined","monitor_silent","programme_disconnected","preview_continued","released"]){
            assert.equal(r[k],true,k);
        }
        assert.equal(r.stream_samples,96000);
        assert.equal(r.programme.verified_samples,96000);
        assert.equal(r.programme.gaps,0);
        assert.equal(r.programme.dropped,0);
        assert.ok(Number.isSafeInteger(r.programme.space_waits) && r.programme.space_waits>=0);
        assert.ok(Number.isSafeInteger(r.programme.space_timeouts) && r.programme.space_timeouts>=0);
        assert.ok(r.programme.space_timeouts<=r.programme.space_waits);
        assert.ok(Number.isSafeInteger(r.programme.max_space_wait_us) && r.programme.max_space_wait_us>=0);
        assert.equal(r.programme.timeout_dropped,0);
        const {split_packets, prefix_samples}=r.programme;
        assert.ok(Number.isSafeInteger(split_packets) && split_packets>=0 && split_packets<=r.programme.space_waits);
        assert.ok(Number.isSafeInteger(prefix_samples) && prefix_samples>=split_packets*1921 &&
            prefix_samples<=split_packets*7679);
        if(!r.programme.space_waits)assert.equal(r.programme.max_space_wait_us,0);
        const {first_queued_ms, min_queued_ms, max_queued_ms, max_read_gap_us} = r.programme;
        assert.ok([first_queued_ms,max_queued_ms,max_read_gap_us].every(Number.isSafeInteger));
        assert.ok(min_queued_ms<=first_queued_ms && first_queued_ms<=max_queued_ms && max_queued_ms<=160);
        assert.ok(max_read_gap_us>0);
        assert.ok(Number.isSafeInteger(r.programme.min_queued_ms) && r.programme.min_queued_ms>=0 && r.programme.min_queued_ms<=160);
        assert.ok(Number.isSafeInteger(r.programme.max_late_us) && r.programme.max_late_us>=0);
        assert.ok(Number.isSafeInteger(r.programme.max_delivery_gap_us) && r.programme.max_delivery_gap_us>0);
        assert.ok(Number.isInteger(r.switch_sample)&&r.switch_sample>=96000&&r.switch_sample%1600===0);
        assert.equal(r.cancelled,true);
        assert.equal(r.stale_rejected,true);
        assert.equal(r.recording_samples,96000);
        stage="clock";
        const clocks=r.simulated_clocks;
        assert.deepEqual(clocks.map(c=>[c.fps,c.device_rate]),[[25,48048],[25,47952],[30,48048],[30,47952]]);
        for(const c of clocks){
            assert.equal(c.pulses,120);
            assert.ok(Number.isInteger(c.peak_ppm)&&c.peak_ppm>0&&c.peak_ppm<=1500);
            assert.ok(c.abs_p95_samples>=0&&c.abs_p95_samples<=480);
            assert.ok(c.peak_samples>=c.abs_p95_samples&&c.peak_samples<=960);
            assert.ok(Math.abs(c.final_samples)<=480);
            const expected=(c.device_rate-r.rate)*c.pulses;
            assert.ok(Math.abs(c.adjusted_samples-expected)<=480);
        }
        if(i)assert.deepEqual(clocks,results[0].simulated_clocks);
        stage="preview";
        for(const [key,min] of [["preview_stall_ms",400],["preview_detached_ms",700],["preview_dropped_samples",1],["elapsed_ms",1900]]){
            assert.ok(Number.isSafeInteger(r[key])&&r[key]>=min,key);
        }
        console.log(i+1,r.elapsed_ms,"ms",r.preview_dropped_samples,"discarded in preview");
        results.push(r);
    }
    stage="overwrite";
    const first=join(root,"sound-1.json");
    const original=digest(first);
    const repeat=spawnSync(desktop,["--check-audio",first],{timeout:8000,windowsHide:true,stdio:"ignore"});
    if(repeat.error)throw repeat.error;
    assert.ok(Number.isInteger(repeat.status)&&repeat.status!==0);
    assert.equal(digest(first),original);
    stage="package";
    assert.deepEqual({desktop:digest(desktop),worker:digest(worker)},binaries);
    writeFileSync(join(root,"summary.json"),JSON.stringify({sha256:binaries,overwrite_refused:true,results},null,2)+"\n",{flag:"wx"});
    console.log("Verified",n,"shared-audio runs and report overwrite protection");
} catch {
    console.error(audioFailure(round,stage,report));
    process.exitCode=1;
}
