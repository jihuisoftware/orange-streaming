// Run the packaged, synthetic-only audio test. The CLI launches its own
// programme mixer and a shared capture process, without opening a device.
import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import { createHash } from "node:crypto";
import { mkdirSync,readFileSync,writeFileSync } from "node:fs";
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
const results=[];
for(let i=0;i<n;i++){
    const path=join(root,"sound-"+(i+1)+".json");
    const run=spawnSync(desktop,["--check-audio",path],{timeout:35000,windowsHide:true,stdio:"ignore"});
    if(run.error)throw run.error;
    const r=JSON.parse(readFileSync(path,"utf8"));
    assert.equal(run.status,0,r.error??"自检异常退出");
    assert.equal(r.error,undefined);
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
    assert.equal(r.recording_samples,96000);
    for(const [key,min] of [["preview_stall_ms",400],["preview_detached_ms",700],["preview_dropped_samples",1],["elapsed_ms",1900]]){
        assert.ok(Number.isSafeInteger(r[key])&&r[key]>=min,key);
    }
    console.log(i+1,r.elapsed_ms,"ms",r.preview_dropped_samples,"discarded in preview");
    results.push(r);
}
const first=join(root,"sound-1.json");
const original=digest(first);
const repeat=spawnSync(desktop,["--check-audio",first],{timeout:8000,windowsHide:true,stdio:"ignore"});
if(repeat.error)throw repeat.error;
assert.ok(Number.isInteger(repeat.status)&&repeat.status!==0);
assert.equal(digest(first),original);
assert.deepEqual({desktop:digest(desktop),worker:digest(worker)},binaries);
writeFileSync(join(root,"summary.json"),JSON.stringify({sha256:binaries,overwrite_refused:true,results},null,2)+"\n",{flag:"wx"});
console.log("Verified",n,"shared-audio runs and report overwrite protection");
