// Verify ONLY the isolated --ignored interrupted_studio_history_and_copy fixture.
import assert from "node:assert/strict";
import { execFileSync } from "node:child_process";
import { createHash } from "node:crypto";
import { readFileSync, readdirSync, writeFileSync } from "node:fs";
import { join } from "node:path";
const root=process.argv[2];
if(!root)throw Error("请提供独立工作台的输出测试目录");
const directory=join(root,"interrupted");
const files=readdirSync(directory);
const report=JSON.parse(readFileSync(join(directory,"result.json"),"utf8"));
const diagnostic=readFileSync(join(directory,"interrupted.jsonl"),"utf8");
const rows=diagnostic.trim().split(/\r?\n/).map(line=>JSON.parse(line));
assert.equal(rows[0].reason,"worker_lost");
assert.equal(rows[0].format,"orange-session-diagnostics");
assert.equal(rows.find(r=>r.type==="recording")?.complete,false);
assert.equal(rows.find(r=>r.type==="recording_run")?.stats.closed,false);
assert.ok(rows.some(r=>r.kind==="ended" && r.detail==="worker_lost"));
for(const key of ["original_preserved","copy_registered","indexed","active_recovery_refused"]){
    assert.equal(report[key],true,key);
}
const copies=files.filter(s=>/^Orange-\d+-\d+-\d+-\d+-recovered-\d+\.mp4$/.test(s));
assert.equal(copies.length,1);
const name=copies[0],original=name.replace(/-recovered-\d+\.mp4$/,".mp4");
assert.ok(files.includes(original));
assert.ok(!diagnostic.includes(original)&&!diagnostic.includes(name));
const path=join(directory,name);
const bin=s=>join(process.env.FFMPEG_BIN??"",s+(process.platform==="win32"?".exe":""));
const {streams}=JSON.parse(execFileSync(bin("ffprobe"),[
    "-v","error","-count_frames","-show_entries","stream=codec_name,nb_read_frames,avg_frame_rate","-of","json",path
]));
const video=streams.find(s=>s.codec_name==="h264"),audio=streams.find(s=>s.codec_name==="aac");
assert.equal(video.avg_frame_rate,"25/1");
assert.equal(+video.nb_read_frames,report.frames);
assert.equal(+audio.nb_read_frames,report.audio_packets);
assert.ok(report.frames>0 && report.audio_packets>0);
execFileSync(bin("ffmpeg"),["-v","error","-xerror","-nostdin","-i",path,"-map","0:v","-map","0:a","-f","null","-"]);
const hash=s=>createHash("sha256").update(readFileSync(join(directory,s))).digest("hex");
const summary={...report,sha256:{original:hash(original),copy:hash(name)},decoded:streams};
writeFileSync(join(directory,"verified.json"),JSON.stringify(summary,null,2)+"\n");
console.log("Recovered and decoded",report.frames,"video frames and",report.audio_packets,"audio packets");
