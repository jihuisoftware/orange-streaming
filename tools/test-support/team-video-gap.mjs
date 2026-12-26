// Verify the controlled two-receiver fault fixture, not arbitrary production
// exports. The receiver timestamps are independent of the worker's send clock.
import assert from "node:assert/strict";
import {execFileSync} from "node:child_process";
import {createHash} from "node:crypto";
import {readFileSync} from "node:fs";
import {join} from "node:path";

const root=process.argv[2];
assert.ok(root,"Pass the schedule-* folder containing video-gap.json");
const read=name=>readFileSync(join(root,name));
const hash=name=>createHash("sha256").update(read(name)).digest("hex");
const run=(name,args)=>execFileSync(join(process.env.FFMPEG_BIN??"", name+(process.platform==="win32"?".exe":"")),args,{maxBuffer:16*1024*1024});
const proof=JSON.parse(read("video-gap.json"));
const report=proof.quality;
assert.equal(proof.cross_minute,true);
assert.equal(report.generations,1);
assert.equal(report.configured,2);
assert.equal(report.open_minutes+report.missing_minutes,0);

// This fixture's CSV contains only machine-generated numeric fields,
// empty cells, and t/f. Do not accept ambiguous quoting or partial lines.
const [head,...lines]=read("video-gap.csv").toString("utf8").replace(/^\uFEFF/,"").trimEnd().split(/\r?\n/);
const columns=head.split(",");
assert.equal(columns.length,new Set(columns).size);
assert.equal(lines.length,report.rows);
assert.equal(lines.length,4);
const rows=lines.map(line=>{
    assert.ok(/^[0-9.,t]+$/.test(line));
    const cells=line.split(",");
    assert.equal(cells.length,columns.length);
    const row=Object.fromEntries(columns.map((key,i)=>[key,cells[i]]));
    assert.equal(row.closed,"t");
    assert.equal(+row.schedule,report.schedule);
    assert.equal(+row.generation,1);
    assert.equal(+row.csv_rows,lines.length);
    assert.equal(+row.target_fps,25);
    assert.ok(+row.video_frames>1);
    return row;
});

function progress(slot){
    const [first,second]=rows.filter(r=>+r.destination===slot);
    assert.equal(+first.minute,0);
    assert.equal(+first.duration_ms,60000);
    assert.equal(+second.minute,1);
    assert.equal(first.node,second.node);
    const prior=+first.last_video_ms;
    const next=60000+(+second.first_video_ms);
    assert.ok(prior>0 && prior<=60000 && next>60000);
    const gap=next-prior;
    const inside=Math.max(+first.max_video_gap_ms,+second.max_video_gap_ms);
    const lane=report.final_video[slot-1];
    assert.equal(lane.destination,slot);
    assert.deepEqual(lane.longest_boundary,{generation:1,destination:slot,from_ms:prior,to_ms:next,duration_ms:gap});
    assert.equal(lane.max_gap_ms,Math.max(inside,gap));
    return {gap_ms:gap,within_minute_max_ms:inside,frames:+first.video_frames+(+second.video_frames),
        retries:+first.retries+(+second.retries),skipped_frames:+first.skipped_frames+(+second.skipped_frames),
        lagged_packets:+first.lagged_packets+(+second.lagged_packets)};
}

function capture(name,expectedFrames){
    const path=join(root,name);
    const info=JSON.parse(run("ffprobe",["-v","error","-show_entries",
        "stream=codec_name,sample_rate:packet=codec_type,pts_time,flags","-of","json",path]));
    assert.ok(info.streams.some(s=>s.codec_name==="h264"));
    assert.ok(info.streams.some(s=>s.codec_name==="aac" && +s.sample_rate===48000));
    const track=type=>info.packets.filter(p=>p.codec_type===type);
    const video=track("video"),audio=track("audio");
    assert.equal(video.length,expectedFrames);
    assert.ok(video[0].flags.includes("K") && audio.length>0);
    const ms=p=>Math.round(Number(p.pts_time)*1000);
    const deltas=packets=>packets.slice(1).map((p,i)=>ms(p)-ms(packets[i]));
    assert.ok(deltas(video).every(t=>t===40));
    assert.ok(deltas(audio).every(t=>t===21 || t===22));
    assert.ok(Math.abs(ms(video[0])-ms(audio[0]))<=50);
    assert.ok(Math.abs(ms(video.at(-1))-ms(audio.at(-1)))<=100);
    run("ffmpeg",["-v","error","-nostdin","-xerror","-i",path,"-map","0:v:0","-map","0:a:0","-f","null","-"]);
    return {sha256:hash(name),video:video.length,audio:audio.length,first_is_keyframe:true,
        duration_ms:ms(video.at(-1))-ms(video[0])+40,video_step_ms:40,audio_step_ms:[21,22]};
}

const fault=progress(1),healthy=progress(2);
assert.equal(report.max_video_gap_ms,fault.gap_ms);
assert.equal(fault.frames,proof.worker_frames);
assert.ok(fault.retries>0 && fault.gap_ms>=proof.pending_video_ms && proof.pending_video_ms>5000);
assert.ok(proof.listener_start_to_decode_ms>0 && proof.listener_start_to_decode_ms<30000);
assert.equal(healthy.frames,proof.healthy_frames);
assert.equal(healthy.retries+healthy.skipped_frames+healthy.lagged_packets,0);
assert.ok(healthy.frames>=1500 && healthy.gap_ms<1000);
const surviving=capture("billing-1.flv",healthy.frames);
const recovered=capture("billing-recovered-0.flv",proof.network_recovered_frames);
console.log(JSON.stringify({csv_sha256:hash("video-gap.csv"),fault,healthy,surviving,recovered,
    listener_start_to_decode_ms:proof.listener_start_to_decode_ms}));
