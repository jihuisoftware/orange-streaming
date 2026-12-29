// Windows-only release validation. Extract the CAB with WiX, compare every
// installed file with the local build, then exercise the extracted desktop.
// No MSI registration or shell shortcut is created.
import assert from "node:assert/strict";
import { verify as verifyNotices } from "./release-notices.mjs";
import { spawnSync, execFileSync } from "node:child_process";
import { createHash } from "node:crypto";
import { mkdirSync, readFileSync, readdirSync, writeFileSync, existsSync, copyFileSync, statSync, constants } from "node:fs";
import { join, resolve, dirname } from "node:path";

const [source, output] = process.argv.slice(2);
assert.ok(process.platform==="win32" && source && output, "Expected a Windows MSI and new evidence directory");
const msi=resolve(source), root=resolve(output);
const target=dirname(dirname(msi));
const digest=file=>createHash("sha256").update(readFileSync(file)).digest("hex");
const checksum=readFileSync(msi+".sha256","utf8").trim().split(/\s+/)[0].toLowerCase();
assert.equal(digest(msi),checksum);
const version=readFileSync("Cargo.toml","utf8").match(/^version = "([0-9.]+)"/m)[1];
assert.ok(msi.endsWith("OrangeStreaming-"+version+"-x64.msi"));
mkdirSync(root);
const wix=process.env.WIX_EXE || join(target,"packaging-tools","wix.exe");
const packageDir=join(root,"试播 程序");
mkdirSync(packageDir);
execFileSync(wix,["msi","decompile","-x",join(root,"cab"),"-o",join(root,"package.wxs"),msi],{windowsHide:true});
const payload=join(root,"cab","File");
const names={DesktopExe:"orange-streaming.exe",AvatarWorkerExe:"orange-avatar-worker.exe",
    MediaWorkerExe:"orange-media-worker.exe",TeamServerExe:"orange-team-server.exe",
    CharacterGuide:"character-formats.md",BlenderGuide:"blender-authoring.md",
    StudioGuide:"studio.md",TeamGuide:"team-service.md",PlatformGuide:"platforms.md",
    NoticeText:"THIRD-PARTY-NOTICES.txt",ComponentIndex:"components.json"};
assert.deepEqual(readdirSync(payload).sort(),Object.keys(names).sort());
for (const [id,name] of Object.entries(names)) {
    const expected=name.endsWith(".exe")?join(target,"packaging",name):resolve("packaging/windows",name);
    if(!["NoticeText","ComponentIndex"].includes(id)) assert.equal(digest(join(payload,id)),digest(expected),name);
    copyFileSync(join(payload,id),join(packageDir,name),constants.COPYFILE_EXCL);
}

verifyNotices(packageDir,"windows");
const data=join(root,"隔离 用户"), orange=join(data,"Orange Streaming");
mkdirSync(join(orange,"SceneStudio"),{recursive:true});
const marker=join(orange,"SceneStudio","draft.json");
writeFileSync(marker,"invalid-existing-draft-never-touch",{flag:"wx"});
const env={...process.env,LOCALAPPDATA:data,HOME:data};
for (const key of Object.keys(env)) if (key.startsWith("ORANGE_")) delete env[key];
const binary=join(packageDir,"orange-streaming.exe");
function run(args,pass=true,exe=binary) {
    const result=spawnSync(exe,args,{env,windowsHide:true,timeout:100000});
    assert.ifError(result.error);
    assert.equal(result.status,pass?0:1,"unexpected exit code for "+args[0]);
    assert.equal(readFileSync(marker,"utf8"),"invalid-existing-draft-never-touch");
    assert.deepEqual(readdirSync(orange),["SceneStudio"]);
    assert.deepEqual(readdirSync(join(orange,"SceneStudio")),["draft.json"]);
    assert.ok(!readdirSync(root).some(name=>name.startsWith("orange-trial-")),"leaked scratch files");
}
run(["--check-notices"]);
const noNotices=join(root,"missing-notices.exe");
copyFileSync(binary,noNotices,constants.COPYFILE_EXCL);
run(["--check-notices"],false,noNotices);
const ff=(exe,args)=>execFileSync(join(process.env.FFMPEG_BIN??"",exe+".exe"),args,{windowsHide:true,maxBuffer:16*1024*1024});
function decode(file,r) {
    const {streams,packets}=JSON.parse(ff("ffprobe",["-v","error","-show_packets","-show_streams",
        "-show_entries","stream=codec_name,width,height,channels,sample_rate,r_frame_rate:packet=codec_type,pts_time","-of","json",file]));
    const v=streams.find(s=>s.codec_name==="h264"),a=streams.find(s=>s.codec_name==="aac");
    const tall=r.canvas==="portrait",fps=tall?30:25;
    assert.deepEqual([v.width,v.height,v.r_frame_rate],tall?[1080,1920,"30/1"]:[1280,720,"25/1"]);
    assert.deepEqual([a.channels,+a.sample_rate],[1,48000]);
    const pts=kind=>packets.filter(p=>p.codec_type===kind).map(p=>+p.pts_time);
    const video=pts("video"),audio=pts("audio");
    const read=args=>ff("ffmpeg",["-nostdin","-v","error","-xerror","-i",file,...args,"-"]);
    const frames=read(["-an","-vf","scale=64:36","-pix_fmt","gray","-fps_mode","passthrough","-f","rawvideo"]);
    const pcm=read(["-vn","-f","s16le"]);
    assert.equal(frames.length,64*36*video.length);
    assert.ok(video.length>=fps*9.8 && Math.abs(video.length/fps-pcm.length/96000)<0.2);
    const flashes=[],tones=[];
    let white=false,voiced=false;
    video.forEach((time,i)=>{
        assert.ok(Math.abs(time-video[0]-i/fps)<.002);
        const light=frames[64*36*i+64*34+32]>160;
        if(light&&!white)flashes.push(time);
        white=light;
    });
    for(let i=0;i+384<=pcm.length;i+=384){
        let power=0;
        for(let j=i;j<i+384;j+=2)power+=pcm.readInt16LE(j)**2;
        const active=power/192>900**2;
        if(active&&!voiced)tones.push(audio[0]+i/96000);
        voiced=active;
    }
    const offsets=flashes.filter(t=>t>=.5&&t<9.5).map(f=>1000*Math.min(...tones.map(t=>Math.abs(t-f))));
    assert.equal(offsets.length,9);
    const p95=offsets.sort((a,b)=>a-b)[Math.ceil(offsets.length*.95)-1];
    assert.ok(p95<=100 && Math.abs(p95-r.sync.abs_p95_ms)<45);
    return {width:v.width,height:v.height,frames:video.length,samples:pcm.length/2,pairs:offsets.length,abs_p95_ms:+p95.toFixed(2)};
}
const cases=[];
for (const [name,flags] of [["横屏 25",["--keep-sample"]],["竖屏 30",["--portrait","--30fps","--1080p","--keep-sample"]],["只留报告",[]]]) {
    const report=join(root,name+".json"),sample=join(root,name+".mp4");
    run(["--check-programme",report,...flags]);
    const r=JSON.parse(readFileSync(report,"utf8"));
    assert.equal(r.version,version);
    assert.equal(r.source,"synthetic_bars_tone");
    assert.equal(r.target_count,0);
    assert.equal(r.passed,true);
    assert.ok(r.preview_pictures>=5 && r.sync.pairs.length>=9 && r.sync.missing===0 && r.sync.abs_p95_ms<=100);
    assert.ok(r.mean_fps>=(flags.includes("--30fps")?30:25)*.95);
    assert.ok(r.fps_samples.length>=7 && r.last_preview_sample>=8*48000);
    const work=r.frame_work;
    assert.ok(work.frames>0 && work.over_budget<=work.frames && work.peak_us>0);
    for(const key of ["inputs_us","composition_us","publish_us"])assert.ok(Number.isSafeInteger(work[key])&&work[key]>0);
    const peak=r.peak_frame;
    assert.ok(Number.isSafeInteger(peak.frame)&&peak.frame>=0&&peak.frame<work.frames);
    let sum=0;
    for(const key of ["inputs_us","composition_us","publish_us"]){
        assert.ok(Number.isSafeInteger(peak[key])&&peak[key]>=0&&peak[key]<=work[key]);
        sum+=peak[key];
    }
    assert.ok(sum<=work.peak_us&&work.peak_us-sum<=2);
    const text=JSON.stringify(r);
    for(const privateText of [root,data,"Orange Streaming","invalid-existing-draft","stream_key","control_token","127.0.0.1"]) {
        assert.ok(!text.includes(privateText));
    }
    const keep=flags.includes("--keep-sample");
    assert.equal(existsSync(sample),keep);
    if(keep)assert.equal(statSync(sample).size,r.recording_bytes);
    const independent=keep?decode(sample,r):null;
    const saved=digest(report);
    run(["--check-programme",report],false);
    assert.equal(digest(report),saved);
    cases.push({canvas:r.canvas,video:r.video,mean_fps:+r.mean_fps.toFixed(2),duration_ms:r.recording_ms,
        bytes:r.recording_bytes,preview_pictures:r.preview_pictures,pairs:r.sync.pairs.length,
        frame_work:work,fps_samples:r.fps_samples,capture_wall_ms:r.capture_wall_ms,
        abs_p95_ms:r.sync.abs_p95_ms,kept:keep,independent});
}
const noWorker=join(root,"no-worker.exe");
copyFileSync(binary,noWorker,constants.COPYFILE_EXCL);
const failure=join(root,"missing.json");
run(["--check-programme",failure],false,noWorker);
assert.equal(JSON.parse(readFileSync(failure,"utf8")).passed,false);
assert.ok(!existsSync(join(root,"missing.mp4")));
const evidence={version,os:"windows",arch:process.arch,source:"extracted MSI",msi_sha256:checksum,files_checked:Object.keys(names).length,
    profile_untouched:true,no_clobber:true,missing_worker_rejected:true,cases};
writeFileSync(join(root,"verified.json"),JSON.stringify(evidence,null,2)+"\n",{flag:"wx"});
console.log(JSON.stringify(evidence));
