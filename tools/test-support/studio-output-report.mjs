// Verify the independent studio controller's local + dual output test directory.
// Only use the fixed test cases in apps/desktop/src/production/tests.rs.
import assert from 'node:assert/strict';
import {readFileSync,writeFileSync,readdirSync,mkdtempSync,rmSync} from 'node:fs';
import {join} from 'node:path';
import {execFileSync} from 'node:child_process';
import {tmpdir} from 'node:os';
import {createHash} from 'node:crypto';

const root=process.argv[2];
if(!root)throw Error("请传入包含 local、owner、assets 和 dual 的输出测试目录");
const read=(dir,file)=>JSON.parse(readFileSync(join(root,dir,file),"utf8"));
const control=read("dual","result.json"),sync=read("local","sync.json");
assert.equal(control.loopback,true);
assert.equal(control.fps,30);
assert.equal(control.second_recording,"portrait");
assert.notEqual(control.resumed,control.tall);
assert.ok(control.restore>control.cover&&control.cut>control.restore);
assert.ok(sync.pairs.length>=4&&sync.abs_p95_ms<=100);
const {cover,restore,cut}=control;
const media=(dir,count)=>{
    const files=readdirSync(join(root,dir)).filter(f=>/^Orange-\d+-\d+-\d+-\d+\.mp4$/.test(f)).sort();
    assert.equal(files.length,count);return files;
};
const dual=media("dual",2),local=media("local",2);
const cases=[
    ["横屏收流","dual","wide.flv",false,true],
    ["竖屏收流","dual","tall.flv",true,true],
    ["竖屏重连","dual","reconnected.flv",true,false],
    ["本机横屏","dual",dual[0],false,true],
    ["另录竖屏","dual",dual[1],true,false],
    ["暂停前","local",local[0],false,false],
    ["继续录像","local",local[1],false,false],
    ["控制端断开","owner",media("owner",1)[0],false,false],
    ["角色与素材","assets",media("assets",1)[0],false,false],
];
const bin=name=>join(process.env.FFMPEG_BIN??"",name+(process.platform==="win32"?".exe":""));
const probe=file=>JSON.parse(execFileSync(bin("ffprobe"),["-v","error","-show_streams","-show_packets","-show_entries","stream=codec_name,width,height,sample_rate,channels,r_frame_rate:packet=codec_type,pts_time,flags","-of","json",file],{maxBuffer:8*1024*1024}));
const decode=(file,extra)=>execFileSync(bin("ffmpeg"),["-nostdin","-loglevel","error","-xerror","-i",file,...extra,"-"],{maxBuffer:32*1024*1024});
const tmp=mkdtempSync(join(tmpdir(),"orange-output-"));
try{
const results=cases.map(([name,dir,filename,tall,inspect],index)=>{
    const file=join(root,dir,filename),info=probe(file);
    const fps=dir==="dual"?30:25;
    const v=info.streams.find(s=>s.codec_name==="h264"),a=info.streams.find(s=>s.codec_name==="aac");
    assert.ok(v&&a);
    assert.equal(v.width,tall?720:1280);
    assert.equal(v.height,tall?1280:720);
    assert.equal(v.r_frame_rate,fps+"/1");
    assert.equal(+a.sample_rate,48000);assert.equal(a.channels,1);
    const frames=info.packets.filter(p=>p.codec_type==="video");
    assert.ok(frames[0].flags.includes("K"));
    for(const [i,packet] of frames.entries()){
        assert.ok(Math.abs(+packet.pts_time-(+frames[0].pts_time)-i/fps)<.002,"video timestamp discontinuity in "+name);
    }
    const image=decode(file,["-vf","scale=64:64:flags=neighbor","-an","-fps_mode","passthrough","-pix_fmt","rgb24","-f","rawvideo"]);
    const pcm=decode(file,["-vn","-ac","1","-ar","48000","-f","s16le"]);
    assert.equal(image.length,frames.length*12288);
    assert.ok(pcm.length>0);
    const peak=(from,to)=>{
        assert.ok(to<=pcm.length/2&&to>from);
        let max=0;for(let k=from;k<to;k++)max=Math.max(max,Math.abs(pcm.readInt16LE(k*2)));
        return max;
    };
    let check=null;
    if(inspect){
        const transitions=[];
        let bars=false;
        for(let n=0;n<frames.length;n++){
            const pos=3*(4096*n+64*23+12);
            const visible=image[pos]>170&&image[pos+1]>170&&image[pos+2]<75;
            if(visible!==bars){transitions.push(n);bars=visible}
        }
        assert.equal(transitions.length,4);
        assert.deepEqual(transitions.slice(0,3),[0,cover/1600,restore/1600]);
        assert.ok(transitions[3]>=cut/1600-18 && transitions[3]<cut/1600);
        const quiet=peak(cover+9600,restore-9600);
        assert.ok(quiet<=2);
        const before=peak(0,cover-4800);
        assert.ok(before>900);
        check={transitions,before,quiet};
    }
    let playable=file;
    if(filename.endsWith(".flv")){
        playable=join(tmp,index+".mp4");
        execFileSync(bin("ffmpeg"),["-nostdin","-n","-v","error","-i",file,"-c","copy","-movflags","+faststart",playable]);
        assert.equal(probe(playable).packets.filter(p=>p.codec_type==="video").length,frames.length);
    }
    const sha256=createHash("sha256").update(readFileSync(file)).digest("hex");
    return {name,dir,filename,sha256,width:v.width,height:v.height,fps,frames:frames.length,audioSamples:pcm.length/2,check,
        src:"data:video/mp4;base64,"+readFileSync(playable).toString("base64")};
});
const verified=results.map(({src,...result})=>result);
writeFileSync(join(root,"verified.json"),JSON.stringify({control,verified},null,2));
const payload=JSON.stringify({control,results,p95:sync.abs_p95_ms}).replaceAll("<","\\u003c");
const page=`<!doctype html><html lang="zh-CN"><meta charset="utf-8"><meta name="viewport" content="width=device-width,initial-scale=1">
<title>Orange Streaming · 录制与推流复验</title>
<style>
body{background:#101923;color:#f4f8fc;font:16px/1.64 system-ui,"Microsoft YaHei",sans-serif;margin:0}main{max-width:1080px;margin:auto;padding:30px 22px}
header,nav,.row{display:flex;justify-content:space-between;gap:9px;align-items:center;flex-wrap:wrap}
header{color:#ffb77e;letter-spacing:1px}h1{margin:18px 0 0;font-size:32px}
p,small,footer{color:#b2c6d9}section{background:#1b2a3b;border:1px solid #32465b;border-radius:14px;padding:20px;margin:18px 0}
button{border-radius:8px;border:1px solid #53677b;background:#23354b;color:inherit;cursor:pointer;font:inherit;padding:6px 12px;flex:auto}
button[aria-pressed=true]{background:#91e4ca;color:#0f2723}video{width:100%;max-height:500px;display:block;background:#0a1320;border-radius:9px;margin-bottom:12px}
#events button{color:#a6eed7}code{font-size:13px;word-break:break-all}summary{cursor:pointer}footer{font-size:14px}
</style><main><header><b>ORANGE STREAMING</b><span id="meta"></span></header>
<h1>独立场景输出</h1><p>九份原始收流和录像经逐帧解码。选择路径回看，前三个切换事件可在最初两路收流和本机横屏录像中对照。</p>
<nav id="tabs"></nav><section><video id="player" playsinline controls preload="metadata"></video>
<div class="row"><strong id="title"></strong><small id="count"></small></div>
<p id="note"></p><nav id="events"></nav><details><summary>核对原文件 SHA-256</summary><code id="hash"></code></details></section>
<footer>测试使用独立进程、本机回环监听器与合成测试音。网页重封装 FLV 为 MP4 后回放，判定依据为原文件的时间戳、色条变化和解码音频。未验证真实平台播放或实体设备。</footer></main>
<script id="data" type="application/json">${payload}</script>
<script>
const el=id=>document.getElementById(id);
const {control:c,results,p95}=JSON.parse(el("data").textContent);
el("meta").textContent=c.os+" · "+c.arch+" · "+c.version;
const p=el("player");p.volume=.18;
const notes=[
 "横屏连接 "+c.wide+" 在竖屏停用和重连期间持续发送。",
 "竖屏初始连接 "+c.tall+"，主动停止该路后文件结束。",
 "重新连接后编号为 "+c.resumed+"。录像从恢复发送时算起。",
 "横屏录像与推流同时开始，停止本地录像时保持网络发送。",
 "不中断推流，新开竖屏录像。",
 "没有网络目标。首段音画绝对偏差 P95 为 "+p95.toFixed(2)+" 毫秒。",
 "暂停后继续录制，得到新的可播放分段。",
 "控制端管道断开，没有发送结束指令。媒体进程自行结束并完成本地文件。",
 "使用独立素材库中的图片、文字、循环视频与透明角色。"
];
function choose(i){
 const item=results[i];p.pause();p.src=item.src;
 tabs.forEach((b,j)=>b.setAttribute("aria-pressed",i===j));
 el("title").textContent=item.name+" · H.264 / AAC";
 el("count").textContent=item.width+" × "+item.height+" · "+item.fps+" fps · "+item.frames+" 帧";
 el("hash").textContent=item.sha256;
 el("note").textContent=notes[i]+(item.check?" 备用中段 PCM 峰值为 "+item.check.quiet+"。选择事件可定位到前半秒。":"");
 el("events").replaceChildren();
 if(item.check)for(const [label,clock] of [["遮挡静音",c.cover],["恢复",c.restore],["淡化完成",c.cut]]){
    const b=document.createElement("button");
    b.textContent=label+" · "+(clock/48000).toFixed(2)+" 秒";
    b.onclick=()=>{p.pause();p.currentTime=Math.max(0,clock/48000-.5)};
    el("events").append(b);
 }
}
const tabs=results.map((v,i)=>{const b=document.createElement("button");b.textContent=v.name;b.onclick=()=>choose(i);el("tabs").append(b);return b});
choose(0);
</script></html>`;
writeFileSync(join(root,"output.html"),page);
console.log("Verified",verified.map(v=>v.frames),"frames by file, 3 synchronized event paths");
}finally{rmSync(tmp,{recursive:true,force:true});}
