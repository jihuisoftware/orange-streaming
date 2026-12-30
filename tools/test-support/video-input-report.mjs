// Cross-check only the generated single-window interop fixtures. Avoid
// reproducing raw subscriber IDs, profile paths or private test titles.
import assert from "node:assert/strict";
import { readFileSync,readdirSync } from "node:fs";
import { join } from "node:path";
import { execFileSync } from "node:child_process";

const root=process.argv[2];
assert.ok(root && process.env.FFMPEG_BIN);
const version=readFileSync("Cargo.toml","utf8").match(/^version = "([0-9.]+)"/m)[1];
const folder=prefix=>{
    const matches=readdirSync(root).filter(n=>n.startsWith(prefix) && /^\d+-\d+$/.test(n.slice(prefix.length)));
    assert.equal(matches.length,1);
    return join(root,matches[0]);
};
const read=file=>JSON.parse(readFileSync(file,"utf8"));
const fields=["scene","layer","elapsed_ms","width","height","polls","available_polls","updates","longest_poll_ms",
    "interruptions","recoveries","current_loss_ms","longest_loss_ms","resizes","producer_changes"];
function content(reading, previous) {
    if (reading.first_frame_ms === null) {
        assert.equal(reading.content, undefined);
        return;
    }
    const c = reading.content;
    assert.equal(typeof c.near_black, "boolean");
    const counts = ["changes", "repeated_updates", "black_ms", "unchanged_ms",
        "longest_black_ms", "longest_unchanged_ms"];
    assert.deepEqual(Object.keys(c).sort(), [...counts, "near_black"].sort());
    for (const k of counts) assert.ok(Number.isSafeInteger(c[k]) && c[k] >= 0, k);
    assert.ok(c.changes + c.repeated_updates < reading.updates);
    for (const k of ["black_ms", "unchanged_ms"]) {
        const peak = "longest_" + k;
        assert.ok(c[k] <= c[peak] && c[peak] <= reading.elapsed_ms);
        if (!reading.available) assert.equal(c[k], 0);
    }
    if (!reading.available) {
        assert.equal(c.near_black, false);
        assert.equal(c.repeated_updates, 0);
    }
    if (!c.near_black) assert.equal(c.black_ms, 0);
    if (previous) {
        for (const k of ["changes", "longest_black_ms", "longest_unchanged_ms"]) {
            assert.ok(previous[k] <= c[k], k);
        }
    }
    return c;
}
function validate(events){
    const totals=new Map();
    let previous=-1;
    for(const e of events){
        assert.ok(Number.isSafeInteger(e.start_48k) && e.start_48k>=0);
        assert.ok(Number.isSafeInteger(e.sample_48k) && e.sample_48k>=e.start_48k && e.sample_48k>=previous);
        assert.ok(Number.isSafeInteger(e.suppressed) && e.suppressed>=0);
        previous=e.sample_48k;
        const r=e.reading;
        assert.equal(r.kind,"window");
        assert.equal(typeof r.available,"boolean");
        assert.ok([null,"waiting","hidden","resizing","size_mismatch","timeout","reconnecting","closed","permission","unavailable"].includes(r.problem));
        assert.equal(r.problem===null,r.available);
        for(const k of fields)assert.ok(Number.isSafeInteger(r[k])&&r[k]>=0,k);
        assert.ok(r.updates<=r.available_polls && r.available_polls<=r.polls);
        assert.ok(r.longest_loss_ms>=r.current_loss_ms);
        assert.equal(r.interruptions-r.recoveries,r.available || r.first_frame_ms===null ? 0 : 1);
        const key=[e.start_48k,r.scene,r.layer].join("-");
        const old=totals.get(key);
        if(old){
            assert.ok(!old.ended && old.elapsed_ms<=r.elapsed_ms);
            for(const k of ["polls","available_polls","updates","resizes","interruptions","recoveries","longest_loss_ms"]){
                assert.ok(old[k]<=r[k]);
            }
        }else assert.equal(e.change,"start");
        totals.set(key,{start_48k:e.start_48k,ended:e.change==="end",available:r.available,problem:r.problem,
            content:content(r,old?.content),
            ...Object.fromEntries(fields.map(k=>[k,r[k]])),merged_changes:e.suppressed});
    }
    const rows=[...totals.values()];
    assert.ok(rows.length && rows.every(r=>r.ended));
    return rows;
}
function diagnostic(dir){
    const raw=readFileSync(join(dir,"diagnostics.jsonl"),"utf8");
    assert.ok(!raw.includes("私有备用标题") && !raw.includes("不导出的场景名称"));
    const lines=raw.trim().split(/\r?\n/).map(row=>JSON.parse(row));
    assert.equal(lines[0].dropped_observations,0);
    return lines.filter(row=>row.kind==="video_input").map(row=>row.video_input);
}
function standby(mode){
    const dir=folder("standby-"+mode+"-");
    const report=read(join(dir,"result.json"));
    const events=diagnostic(dir);
    assert.deepEqual(events,report.capture_health);
    const rows=validate(events);
    assert.equal(rows.length,1);
    if(mode==="size-lock"){
        const lock=report.size_guard;
        for(const pair of [lock.expected,lock.resized]){
            assert.ok(Array.isArray(pair)&&pair.length===2&&pair.every(v=>Number.isInteger(v)&&v>=1&&v<=8192));
        }
        assert.notDeepEqual(lock.expected,lock.resized);
        assert.equal(lock.problem,"size_mismatch");
        assert.ok(events.some(e=>e.change==="interrupted"));
        assert.deepEqual(report.on.blocked_by,{scene:6,layer:2,source:"window"});
        assert.equal(report.after_window_returns.blocked_by,null);
    }else{
        assert.ok(events.some(e=>e.change==="interrupted"&&e.reading.problem==="hidden"));
    }
    assert.ok(events.some(e=>e.change==="recovered"&&e.reading.available));
    assert.ok(report.after_window_returns.active && !report.off.active);
    const video={};
    for(const key of ["landscape","portrait","recording"]){
        const {frames,aac,middle_peak}=report[key];
        assert.ok(frames>0 && aac>0 && middle_peak===0);
        video[key]={frames,aac,middle_peak};
    }
    return {summary:rows[0],hide_to_observation_ms:Number(report.hide_to_observation_ms),
        silent_blocks:Number(report.silent_monitor_blocks),manual_return:true,video};
}
if(process.argv[3]==="--size-only"){
    console.log(JSON.stringify({version,size_lock:standby("size-lock")}));
    process.exit(0);
}
const switched=validate(read(join(root,"window-quality.json")));
assert.equal(switched.length,2);
const last=switched.at(-1);
assert.ok(!last.available && last.interruptions>=4 && last.resizes>=6 && last.current_loss_ms>=250);
assert.ok(last.content.longest_black_ms >= 3000 && last.content.longest_unchanged_ms >= 3000);
assert.ok(last.content.changes >= 2);
const shared=validate(diagnostic(folder("standby-shared-window-")));
assert.equal(shared.length,2);
const delay=[];
for(const fps of [25,30]){
    const sample=read(join(folder("sync-window-"),fps+".json"));
    assert.equal(sample.delta_frames*1000/fps,400);
    assert.equal(sample.normal_and_delayed[0][1],sample.normal_and_delayed[1][1]);
    delay.push({fps,frames:Number(sample.frames),offset_frames:Number(sample.delta_frames),lost_together:true});
}
const capture=readdirSync(root).filter(n=>/^window-\d+-\d+\.flv$/.test(n));
assert.equal(capture.length,1);
const ffprobe=join(process.env.FFMPEG_BIN,process.platform==="win32"?"ffprobe.exe":"ffprobe");
const video_packets=Number(execFileSync(ffprobe,["-v","error","-select_streams","v:0","-count_packets",
    "-show_entries","stream=nb_read_packets","-of","csv=p=0",join(root,capture[0])],{encoding:"utf8",windowsHide:true}));
assert.ok(video_packets>0);
console.log(JSON.stringify({version,os:"windows",source:"dedicated synthetic test window",
    physical_camera:false,public_stream:false,video_packets,switched,shared,delay,
    builtin:standby("window"),custom:standby("loop"),size_lock:standby("size-lock")},null,2));
