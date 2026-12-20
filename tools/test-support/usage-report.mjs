// Read a disposable team scheduling test. Only report local, numeric evidence,
// never the runner name, channel credentials, prompts, account or host paths.
import assert from "node:assert/strict";
import { execFileSync } from "node:child_process";
import { readFileSync } from "node:fs";
import { join } from "node:path";

const folder = process.argv[2];
assert.ok(folder && process.env.ORANGE_TEST_TEAM_SERVER && process.env.FFMPEG_BIN);
const read = name => JSON.parse(readFileSync(join(folder, name), "utf8"));
const app = process.env.ORANGE_TEST_TEAM_SERVER;
const ff = name => join(process.env.FFMPEG_BIN, name + (process.platform==="win32" ? ".exe" : ""));
const settings = { encoding: "utf8", windowsHide: true, timeout: 60000 };
const bill = read("billing.json");
const session = read("result.json");
const report = JSON.parse(execFileSync(app, ["verify-usage",join(folder,"usage.csv")],settings));
const version = readFileSync("Cargo.toml","utf8").match(/^version = "([0-9.]+)"/m)[1];

function observe(name, complete = true) {
    const file = join(folder,name+".flv");
    if (complete) {
        execFileSync(ff("ffmpeg"),["-v","error","-xerror","-i",file,"-map","0:v:0","-map","0:a:0","-f","null","-"],settings);
    }
    const times = JSON.parse(execFileSync(ff("ffprobe"),["-v","error","-select_streams","v:0","-show_packets",
        "-show_entries","packet=dts_time","-of","json",file],settings)).packets.map(p=>Math.round(1000*Number(p.dts_time)));
    assert.ok(times.length>10 && times.every(Number.isFinite));
    let gap = 0;
    for(let i=1;i<times.length;i++) {
        assert.ok(times[i]>times[i-1]);
        gap = Math.max(gap,times[i]-times[i-1]);
    }
    return {video_packets:times.length,max_step_ms:gap,decoded:complete};
}

const cost = row => Math.round((row.programme_ms*row.programme_fen_hour+row.output_ms*row.output_fen_hour)/3600000)+row.model_calls*row.model_fen_call;
assert.ok(report.partial>=1 && report.rejected_checkpoints===0);
assert.equal(bill.partial_show.coverage,"partial");
assert.equal(bill.settled_show.coverage,"complete");
for(const row of [bill.partial_show,bill.settled_show]) assert.equal(cost(row),row.cost_fen);

const receivers = session.scheduled_outputs.map((o,i)=>{
    const observed=observe("out-"+i);
    assert.equal(observed.video_packets,Number(o.video_packets));
    return observed;
});
assert.equal(receivers.length,4);
assert.equal(session.publisher_links.length,4);
assert.equal(session.generations.length,2);
assert.ok(session.generations.some(g=>g.reason==="lease_expired"));
assert.ok(session.publisher_links.every(l=>l.peak_concurrent===1));
const unaffected = [observe("primary-2"),observe("primary-3")];
const healthy = observe("billing-1");
const interrupted = observe("billing-0",false);
const recovered = observe("billing-recovered-0");
const outputs = bill.generation.outputs;
assert.equal(healthy.video_packets,outputs.out1.frames);
assert.equal(recovered.video_packets,bill.reconnected_file_frames);
assert.equal((outputs.out0.frames+outputs.out1.frames)*40,bill.settled_show.output_ms);
assert.ok(outputs.out0.retries>0);
assert.equal(outputs.out1.retries,0);
console.log(JSON.stringify({
    version,topology:"one Windows x64 host, temporary PostgreSQL, two teams, four RTMP loopback receivers",
    physical_failover:false,public_channels:false,receivers,
    failover:{links:session.publisher_links,decode_seconds:session.takeover_decode_secs,unaffected,
        generations:session.generations.map(({generation,reason,lease_wait_ms,restart_ms})=>({generation,reason,lease_wait_ms,restart_ms})),
        coverage:bill.partial_show.coverage,programme_ms:bill.partial_show.programme_ms},
    isolated_reconnect:{healthy,interrupted,recovered,sender_frames:outputs.out0.frames,
        sender_minus_observed:outputs.out0.frames-interrupted.video_packets-recovered.video_packets,
        retries:outputs.out0.retries,programme_ms:bill.settled_show.programme_ms,output_ms:bill.settled_show.output_ms,
        model_calls:bill.settled_show.model_calls,cost_fen:bill.settled_show.cost_fen},
    csv:report
}));
