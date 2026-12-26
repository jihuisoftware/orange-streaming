// Cross-check the completed endurance harness outputs and fingerprint raw
// evidence. Run after controlled_dual_output_soak exits successfully.
import {readFileSync,writeFileSync,createReadStream,statSync} from "node:fs";
import {join} from "node:path";
import {createHash} from "node:crypto";
import assert from "node:assert/strict";
const root=process.argv[2];
if(!root)throw Error("请传入完成双路收流核验的目录");
const read=name=>readFileSync(join(root,name),"utf8");
const lines=name=>read(name).trim().split(/\r?\n/).map(line=>JSON.parse(line));
const run=JSON.parse(read("run.json")),result=JSON.parse(read("result.json"));
assert.equal(result.verified_seconds,run.duration_seconds);
assert.ok(result.wall_ms>=1000*run.duration_seconds);
assert.equal(run.fps,25);
assert.equal(run.long_edge,1280);
assert.equal(result.receivers.length,2);
const telemetry=lines("metrics.jsonl"),diag=lines("diagnostics.jsonl");
assert.equal(telemetry.length,result.samples);
assert.equal(diag[0].mode,"test_pattern");
assert.equal(diag[0].dropped_observations,0);
assert.equal(diag[0].reason,"operator_stop");
const destinations=diag.filter(r=>r.type==="destination");
assert.equal(destinations.length,2);
const active=telemetry.filter(r=>r.wide&&r.tall&&Number.isFinite(r.fps));
assert.ok(active.length>1);
for(let i=1;i<active.length;i++){
    assert.ok(active[i].at_ms>active[i-1].at_ms);
    assert.ok(active[i].frame>active[i-1].frame);
}
const late=active.filter(r=>r.fps<24).map(({at_ms,frame,fps})=>({at_ms,frame,fps}));
const warm=telemetry.filter(r=>r.at_ms>=60000);
const rss=warm.map(s=>s.process.rss_bytes);
assert.equal(rss[0]??null,result.after_minute);
assert.equal(rss.at(-1)??null,result.final_rss);
const report={
    version:run.worker_version, seconds:run.duration_seconds, wall_ms:result.wall_ms,
    scope:run.scope,viewer_confirmation:diag[0].viewer_confirmation,gpu_memory_measured:run.gpu_memory_measured,
    sampled_peak_bytes:Math.max(...telemetry.map(r=>r.process.rss_bytes)),
    process_peak_bytes:Math.max(...telemetry.map(r=>r.process.peak_rss_bytes)),
    after_minute_to_last_bytes:rss.length?rss.at(-1)-rss[0]:null,
    sample_count:active.length, low_fps_samples:late, outputs:[],files:{}
};
assert.equal(report.sampled_peak_bytes,result.peak_sampled_rss);
for(const [i,canvas] of ["landscape","portrait"].entries()){
    const dest=destinations.find(d=>d.canvas===canvas);
    assert.equal(dest.retries,0);
    assert.equal(dest.quality.skipped_frames,0);
    assert.equal(dest.quality.lagged_packets,0);
    const minutes=diag.filter(r=>r.type==="output_minute"&&r.destination===dest.id).map(r=>r.stats);
    assert.ok(minutes.length>=Math.floor(run.duration_seconds/60));
    for(const m of minutes)assert.equal(m.skipped_frames+m.lagged_packets+m.retries,0);
    const q=result.receivers[i],stats=JSON.parse(read("out"+i+".sync.json"));
    assert.ok(q.video_frames>=run.duration_seconds*25);
    assert.ok(q.audio_packets*1024>=run.duration_seconds*48000);
    assert.equal(stats.truncated,false);
    assert.equal(stats.pairs.length,q.measurements);
    assert.equal(stats.missing,0);
    assert.ok(stats.pairs.length>=run.duration_seconds-2);
    assert.ok(stats.pairs.every((p,j)=>Number.isFinite(p.offset_ms)&&(!j||p.flash_sample>stats.pairs[j-1].flash_sample)));
    const offsets=stats.pairs.map(p=>Math.abs(p.offset_ms)).sort((a,b)=>a-b);
    assert.equal(offsets[Math.ceil(offsets.length*.95)-1],q.abs_p95_ms);
    assert.equal(stats.abs_p95_ms,q.abs_p95_ms);
    assert.ok(q.abs_p95_ms<=100);
    assert.ok(Math.abs(q.last_ms-q.first_ms)<10);
    assert.ok(Math.abs(stats.change_ms??0)<10);
    assert.equal(stats.minutes.reduce((n,m)=>n+m.pairs,0),stats.pairs.length);
    const log=read("out"+i+".log").split(/\r?\n/).filter(Boolean);
    report.outputs.push({...q,canvas,media_duration_ms:stats.duration_ms,
        demux_io_errors:log.filter(line=>line.includes("Error during demuxing: I/O error")).length,
        log_lines:log.length,wall_minus_video_ms:result.wall_ms-stats.duration_ms,peak_queue:dest.quality.queue_peak,skipped:dest.quality.skipped_frames,
        retries:dest.retries,lagged_packets:dest.quality.lagged_packets,max_abs_ms:offsets.at(-1),
        beyond_100ms:offsets.filter(n=>n>100).length,minutes:stats.minutes.length,
        min_minute_mean_fps:Math.min(...minutes.map(m=>m.mean_fps).filter(Number.isFinite))});
}
const files=["run.json","metrics.jsonl","diagnostics.jsonl","out0.flv","out1.flv","out0.log","out1.log","out0.sync.json","out1.sync.json","result.json"];
const resourceRows=diag.filter(r=>r.type==="process_minute");
const [major,minor,patch]=run.worker_version.split(".").map(Number);
if(result.send_overlap || major>0 || minor>2 || (minor===2 && patch>=82)){
    // This fixture requires one uninterrupted connection per receiver.
    // Recompute the intersection independently of the in-app summary.
    assert.equal(report.viewer_confirmation,"unverified");
    const rows=diag.filter(r=>r.type==="send_review");
    assert.equal(rows.length,1);
    const {lanes,pairs,max_gap_ms,lost_observations}=rows[0].stats;
    assert.equal(max_gap_ms,3000);
    assert.equal(lost_observations,0);
    assert.equal(lanes.length,2);
    assert.equal(pairs.length,1);
    assert.equal(pairs[0].loopback,true);
    assert.equal(pairs[0].distinct_labels,false);
    assert.deepEqual([pairs[0].left,pairs[0].right].sort(),destinations.map(d=>d.id).sort());
    const spans=diag.filter(r=>r.type==="send_interval");
    assert.equal(spans.length,2);
    const coverage=ms=>({duration_ms:ms,longest_ms:ms,periods:1});
    for(const {id} of destinations){
        const lane=lanes.find(l=>l.id===id);
        assert.ok(lane.loopback && lane.connections===1 && lane.unchecked===1);
        assert.equal(lane.platform_av+lane.platform_incomplete+lane.controlled,0);
        const s=spans.find(r=>r.destination===id).stats;
        const c=diag.find(r=>r.type==="output_connection"&&r.destination===id).stats;
        assert.equal(s.connection,c.connection);
        assert.equal(s.start_ms,c.first_report_ms);
        assert.equal(s.end_ms,c.last_progress_ms);
        assert.ok(s.end_ms>s.start_ms && s.end_ms-s.start_ms<=(s.reports-1)*max_gap_ms);
        assert.deepEqual(lane.coverage,coverage(s.end_ms-s.start_ms));
    }
    const [a,b]=spans.map(r=>r.stats);
    const ms=Math.min(a.end_ms,b.end_ms)-Math.max(a.start_ms,b.start_ms);
    assert.ok(ms>0 && ms+2000>=1000*run.duration_seconds);
    assert.deepEqual(pairs[0].overlap,coverage(ms));
    assert.deepEqual(result.send_overlap,coverage(ms));
    report.send_overlap=coverage(ms);
    if(major>0 || minor>2 || (minor===2 && patch>=99)){
        // All four payload tracks must span the requested time together.
        // Match counts to independently demuxed files, not the sending UI.
        const runs=diag.filter(r=>r.type==="track_send_interval");
        assert.equal(runs.length,4);
        for(const dest of destinations){
            const lane=lanes.find(l=>l.id===dest.id);
            const connection=diag.find(r=>r.type==="output_connection"&&r.destination===dest.id).stats;
            const output=report.outputs.find(o=>o.canvas===dest.canvas);
            assert.equal(lane.tracks.breaks,0);
            const both=["audio","video"].map(track=>{
                const row=runs.find(r=>r.destination===dest.id&&r.track===track);
                assert.equal(row.connection,connection.connection);
                const {first_ms,last_ms,max_gap_ms,packets}=row.stats;
                assert.ok([first_ms,last_ms,max_gap_ms,packets].every(Number.isSafeInteger));
                assert.ok(first_ms>=0 && last_ms>first_ms && last_ms<=connection.closed_ms);
                assert.ok(max_gap_ms>0 && max_gap_ms<=rows[0].stats.max_gap_ms);
                assert.ok((packets-1)*max_gap_ms>=last_ms-first_ms);
                assert.equal(packets,output[track==="audio"?"audio_packets":"video_frames"]);
                assert.equal(packets,lane.tracks[track].packets);
                assert.deepEqual(lane.tracks[track].coverage,coverage(last_ms-first_ms));
                return row.stats;
            });
            assert.deepEqual(lane.tracks.simultaneous,coverage(
                Math.min(...both.map(r=>r.last_ms))-Math.max(...both.map(r=>r.first_ms))));
        }
        const common=Math.min(...runs.map(r=>r.stats.last_ms))-Math.max(...runs.map(r=>r.stats.first_ms));
        assert.ok(common>=run.duration_seconds*1000);
        assert.deepEqual(pairs[0].av_overlap,coverage(common));
        assert.deepEqual(result.av_overlap,coverage(common));
        report.av_overlap=coverage(common);
        report.track_runs=runs;
    }
}
if(result.receiver_logs || major>0 || minor>2 || (minor===2 && patch>=81)){
    const observed=JSON.parse(read("receiver-logs.json"));
    assert.deepEqual(observed,result.receiver_logs);
    assert.equal(observed.length,2);
    for(const [i,row] of observed.entries()){
        assert.equal(row.demux_io_errors,report.outputs[i].demux_io_errors);
        assert.equal(row.before_shutdown,false);
        if(row.demux_io_errors){
            assert.ok(Number.isSafeInteger(row.first_us_from_shutdown)&&row.first_us_from_shutdown>=0);
        }else{
            assert.equal(row.first_us_from_shutdown,null);
        }
        report.outputs[i].first_io_error_us_from_shutdown=row.first_us_from_shutdown;
    }
    for(const dest of destinations){
        const ends=diag.filter(e=>e.type==="event"&&e.destination===dest.id&&e.kind==="publish_end");
        assert.equal(ends.length,1);
        assert.equal(ends[0].detail,"本机已写出结束指令");
    }
    assert.ok(!diag.some(e=>e.kind==="publish_end"&&!e.destination));
    report.stop_commands_written=destinations.length;
    files.push("receiver-logs.json");
}
if(resourceRows.length || major>0 || minor>2 || (minor===2 && patch>=80)){
    const minutes=JSON.parse(read("process-minutes.json"));
    assert.ok(minutes.length>0 && resourceRows.every(r=>r.unreadable===false));
    assert.deepEqual(minutes,resourceRows.map(r=>r.stats));
    const dedicated=[], local=[], nonlocal=[];
    let gpuSamples=0,nonlocalSamples=0,pressure=0;
    let cpuUs=0,measured=0,last=0,peak=0,longest=0;
    for(const [index,row] of minutes.entries()){
        assert.equal(row.minute,index);
        assert.ok(row.elapsed_ms>last && row.samples>0 && row.missing===0);
        assert.equal(Math.floor((row.elapsed_ms-1)/60000),row.minute);
        assert.ok(row.measured_ms<=row.elapsed_ms-last && row.cpu_us>=0);
        assert.ok(row.rss_bytes>0 && row.peak_rss_bytes>=row.rss_bytes);
        if(row.peak_dedicated_bytes!=null){
            assert.ok(Number.isSafeInteger(row.peak_dedicated_bytes) && row.peak_dedicated_bytes>=0);
            dedicated.push(row.peak_dedicated_bytes);
        }
        if(row.graphics!=null){
            const g=row.graphics;
            const safe=n=>Number.isSafeInteger(n)&&n>=0;
            assert.ok(safe(g.samples)&&g.samples>0&&g.samples<=row.samples+row.missing);
            assert.ok(safe(g.over_budget_samples)&&g.over_budget_samples<=g.samples);
            assert.ok(safe(g.nonlocal_samples)&&g.nonlocal_samples<=g.samples);
            assert.ok(safe(g.peak_local_bytes));
            assert.equal(g.peak_nonlocal_bytes!=null,g.nonlocal_samples>0);
            if(g.nonlocal_samples){assert.ok(safe(g.peak_nonlocal_bytes));nonlocal.push(g.peak_nonlocal_bytes)}
            if(g.latest){
                const m=g.latest;
                assert.ok(safe(m.adapters)&&m.adapters>0);
                assert.ok(safe(m.local_bytes)&&m.local_bytes<=g.peak_local_bytes&&safe(m.local_budget_bytes));
                assert.ok(m.local_bytes>0||m.local_budget_bytes>0);
                assert.equal(m.nonlocal_bytes!=null,m.nonlocal_budget_bytes!=null);
                if(m.nonlocal_bytes!=null)assert.ok(safe(m.nonlocal_bytes)&&safe(m.nonlocal_budget_bytes)&&g.nonlocal_samples>0&&m.nonlocal_bytes<=g.peak_nonlocal_bytes);
                assert.equal(typeof m.over_budget,"boolean");
                if(m.over_budget)assert.ok(g.over_budget_samples>0);
                else assert.ok(g.over_budget_samples<g.samples&&m.local_bytes<=m.local_budget_bytes&&m.nonlocal_bytes<=m.nonlocal_budget_bytes);
            }
            local.push(g.peak_local_bytes);gpuSamples+=g.samples;nonlocalSamples+=g.nonlocal_samples;
            pressure+=g.over_budget_samples;
        }
        measured+=row.measured_ms;
        cpuUs+=row.cpu_us;
        peak=Math.max(peak,row.peak_rss_bytes);
        longest=Math.max(longest,row.longest_gap_ms);
        last=row.elapsed_ms;
    }
    assert.ok(measured>=result.verified_seconds*1000 && cpuUs>0);
    const begin=telemetry[0],end=telemetry.at(-1);
    const handleCPU=(end.process.cpu_ms-begin.process.cpu_ms)*100/(end.at_ms-begin.at_ms);
    // Observation windows differ. Preserve both readings and their differences.
    report.process={
        minutes:minutes.length,measured_ms:measured,longest_gap_ms:longest,
        worker_cpu_percent:cpuUs/(10*measured),handle_cpu_percent:handleCPU,
        worker_rss_peak_bytes:peak,handle_rss_peak_bytes:report.sampled_peak_bytes,
        dedicated_minutes:dedicated.length,peak_dedicated_bytes:dedicated.length?Math.max(...dedicated):null
    };
    if(local.length)report.process.graphics={minutes:local.length,samples:gpuSamples,nonlocal_samples:nonlocalSamples,
        over_budget_samples:pressure,peak_local_bytes:Math.max(...local),peak_nonlocal_bytes:nonlocal.length?Math.max(...nonlocal):null};
    report.gpu_memory_measured=local.length+dedicated.length>0;
    if(major>0 || minor>2 || (minor===2 && patch>=88)){
        assert.equal(result.gpu_memory_measured,report.gpu_memory_measured);
        assert.equal(run.independent_gpu_counter,false);
    }
    files.push("process-minutes.json");
}
for(const name of files){
    const path=join(root,name),sum=createHash("sha256");
    for await(const chunk of createReadStream(path))sum.update(chunk);
    report.files[name]={length:statSync(path).size,sha256:sum.digest("hex")};
}
writeFileSync(join(root,"audit.json"),JSON.stringify(report,null,2)+"\n");
console.log("Audited",report.version,report.seconds,"seconds",report.outputs.map(o=>[o.canvas,o.video_frames,o.measurements,o.abs_p95_ms]),late.length,"samples below 24 fps");
