// Rebuild the verdict from the isolated test directory. Do not read or
// embed member keys, room contents, generated answers, or media files.
import assert from "node:assert/strict";
import {execFileSync} from "node:child_process";
import {createHash} from "node:crypto";
import {createReadStream, readFileSync, existsSync} from "node:fs";
import {createInterface} from "node:readline";
import {join} from "node:path";

const [root]=process.argv.slice(2);
const exe=process.env.ORANGE_TEST_TEAM_SERVER;
assert.ok(root && exe,"Pass the endurance directory and set ORANGE_TEST_TEAM_SERVER");
assert.ok(!existsSync(join(root,"stop.request")),"operator stopped the trial");
const read=name=>readFileSync(join(root,name));
const result=JSON.parse(read("result.json"));
const hash=bytes=>createHash("sha256").update(bytes).digest("hex");
const pct=a=>[...a].sort((x,y)=>x-y)[Math.ceil(a.length*.95)-1];
const positive=n=>Number.isSafeInteger(n)&&n>0;
const {seconds,observed_ms:elapsed,cycles_per_room:rounds,rooms}=result;
assert.ok(positive(seconds)&&seconds>=60&&seconds<=86400&&positive(rounds));
assert.ok(positive(elapsed)&&elapsed>=seconds*1000);
assert.equal(result.physical_hosts,1);
assert.equal(result.public_platforms,0);
assert.equal(result.isolated_cycles,Math.ceil(rounds/2));
assert.equal(result.simultaneous_cycles,Math.floor(rounds/2));
assert.equal(rooms.length,2);
for(const key of ["team","room","node"]){
    assert.ok(rooms.every(r=>positive(r[key])));
    assert.notEqual(rooms[0][key],rooms[1][key]);
}

const windowHash=createHash("sha256");
const chronological=createReadStream(join(root,"observations.jsonl"));
chronological.on("data",chunk=>windowHash.update(chunk));
const lines=createInterface({input:chronological,crlfDelay:Infinity});
let count=0,cycle=0,priorTime=-1,priorSample=-1,maxPollGap=0;
let prior=result.receiver_start;
const before=prior.map(room=>room.map(s=>s.voiced));
const drafts=[[],[]],quiet=[[],[]];
function checkStreams(next,progress){
    assert.equal(next.length,2);
    for(let room=0;room<2;room++){
        assert.equal(next[room].length,2);
        for(let i=0;i<2;i++){
            const s=next[room][i],p=prior[room][i];
            assert.equal(s.video,s.primary+s.backup);
            for(const key of ["video","audio_samples","voiced","changes","primary","backup"]){
                assert.ok(Number.isSafeInteger(s[key])&&s[key]>=p[key]);
            }
            if(progress)assert.ok(s.video>p.video&&s.audio_samples>p.audio_samples);
            assert.ok(s.audio_rounding_samples<=48);
            assert.equal(s.end_io,0);
        }
    }
    prior=next;
}

for await(const line of lines){
    const row=JSON.parse(line);
    assert.ok(Number.isSafeInteger(row.elapsed_ms)&&row.elapsed_ms>=priorTime&&row.elapsed_ms<=elapsed);
    priorTime=row.elapsed_ms;
    if(row.decoded){
        assert.equal(row.cycle,undefined);
        checkStreams(row.decoded,count>0);
        if(priorSample>=0)maxPollGap=Math.max(maxPollGap,row.elapsed_ms-priorSample);
        priorSample=row.elapsed_ms;
        count++;
    }else{
        cycle++;
        assert.equal(row.cycle.length,2);
        for(let room=0;room<2;room++){
            const event=row.cycle[room];
            assert.equal(event.round,cycle);
            assert.equal(event.room,room+1);
            assert.equal(event.action_count,6);
            assert.ok(positive(event.draft_ms)&&positive(event.interrupt_to_observed_quiet_ms));
            drafts[room].push(event.draft_ms);
            quiet[room].push(event.interrupt_to_observed_quiet_ms);
            assert.deepEqual(event.voiced_before,before[room],"unexpected speech between cycles");
            for(let i=0;i<2;i++){
                const s=event.receiver[i];
                assert.equal(s.changes,cycle*2);
                assert.equal(s.on_backup,false);
                assert.ok(event.voiced_at_review[i]>=before[room][i]+4);
                assert.ok(s.voiced>event.voiced_at_review[i]+5&&s.quiet_samples>=19200);
                before[room][i]=s.voiced;
            }
        }
    }
}
assert.equal(cycle,rounds);
assert.equal(count,result.samples);
assert.ok(count>=2);
maxPollGap=Math.max(maxPollGap,elapsed-priorSample);
assert.ok(maxPollGap<=10000,"sampling interruption");
checkStreams(result.receiver_end,false);
const summaries=[];
for(let n=0;n<2;n++){
    const r=rooms[n];
    assert.equal(r.tracks.length,2);
    const path=join(root,"room-"+(n+1)+".csv");
    const quality=JSON.parse(execFileSync(exe,["verify-quality",path],{encoding:"utf8",windowsHide:true}));
    assert.deepEqual(quality,r.quality);
    assert.equal(quality.room,r.room);
    assert.equal(quality.generations,1);
    assert.equal(quality.configured,2);
    assert.equal(quality.missing_minutes+quality.open_minutes+quality.skipped_frames+
        quality.lagged_packets+quality.retries+quality.process_missing,0);
    assert.ok(quality.measured_ms>=seconds*1000&&quality.observed_output_ms>=seconds*1000);
    assert.ok(positive(quality.process_samples)&&positive(quality.peak_rss_bytes));
    const csv=read("room-"+(n+1)+".csv");
    const [head,...raw]=csv.toString("utf8").trim().split(/\r?\n/);
    const columns=head.split(",");
    const rows=raw.map(line=>{
        const cells=line.split(",");
        assert.equal(cells.length,columns.length);
        return Object.fromEntries(columns.map((k,i)=>[k,cells[i]]));
    });
    assert.ok(rows.every(x=>+x.node===r.node&&+x.room===r.room&&x.closed==="t"));
    const lanes=r.tracks.map(({receiver:s,publisher:p},i)=>{
        assert.equal(p.connections,1);
        assert.equal(p.peak_concurrent,1);
        assert.equal(p.output,i);
        assert.equal(s.voiced,before[n][i]);
        assert.equal(s.changes,rounds*2);
        assert.ok(s.backup>=3*rounds&&s.primary>s.backup);
        assert.equal(s.video,s.primary+s.backup);
        assert.ok(Math.abs(s.video*1920-s.audio_samples)<=4800);
        assert.ok(s.audio_rounding_samples<=48);
        const sent=rows.filter(row=>+row.destination===i+1).reduce((z,row)=>z+Number(row.video_frames),0);
        assert.equal(s.video,sent);
        const a=result.receiver_start[n][i],b=result.receiver_end[n][i];
        const fps=(b.video-a.video)*1000/elapsed;
        assert.ok(fps>=23.75&&Math.abs(result.fps[n*2+i]-fps)<1e-6);
        return {frames:s.video,fps,voiced_blocks:s.voiced,backup_frames:s.backup,shutdown_io:s.end_io};
    });
    assert.equal(quality.video_frames,lanes[0].frames+lanes[1].frames);
    assert.equal(r.output_ms,quality.video_frames*40);
    assert.equal(r.calls,rounds);
    assert.equal(r.cost_fen,Math.round((r.programme_ms*3600+r.output_ms*1800)/3600000)+17*rounds);
    summaries.push({lanes,quality_sha256:hash(csv),cpu_pct_one_core:quality.cpu_us/(10*quality.measured_ms),
        peak_rss_bytes:quality.peak_rss_bytes,peak_dedicated_bytes:quality.peak_dedicated_bytes,
        dedicated_minutes:quality.dedicated_minutes,graphics:quality.graphics,longest_queue_rise:quality.longest_queue_rise,
        queue_peak:quality.queue_peak,max_age_ms:quality.max_age_ms,draft_p95_ms:pct(drafts[n]),
        interrupt_to_observed_quiet_p95_ms:pct(quiet[n]),cost_fen:r.cost_fen});
}
console.log(JSON.stringify({version:result.version,scope:"one host, two logical nodes and four local receivers",
    elapsed_ms:elapsed,rounds,samples:count,max_poll_gap_ms:maxPollGap,
    result_sha256:hash(read("result.json")),observations_sha256:windowHash.digest("hex"),rooms:summaries},null,2));
