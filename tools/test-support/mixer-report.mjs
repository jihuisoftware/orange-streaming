// Verify and present the native rehearsal desk's three synthetic buses.
// node tools/test-support/mixer-report.mjs target/interop/mixing-...
import {readFileSync,writeFileSync} from "node:fs";
import {join} from "node:path";
import assert from "node:assert/strict";
import {createHash} from "node:crypto";
const root=process.argv[2];
if(!root)throw Error("请指定合成信号证据目录");
const data=JSON.parse(readFileSync(join(root,"result.json"),"utf8"));
assert.equal(data.hardware_inputs,false);
assert.equal(data.played_to_device,false);
assert.equal(data.rate,48000);
assert.equal(data.delay_samples,9600);
assert.deepEqual(data.frequencies,[440,660,880]);
assert.deepEqual(data.channels,["stream","recording","monitor"]);
assert.deepEqual(data.start_seconds,[0,2,4,6,8]);
const rate=data.rate;
function magnitude(buffer,start,hz){
    // Goertzel analysis on one second of exported PCM, independent of the
    // render test's quadrature accumulator.
    const c=2*Math.cos(Math.PI*2*hz/rate);
    let a=0,b=0;
    for(let i=start;i<start+rate;i++){
        const next=buffer.readInt16LE(44+2*i)+c*a-b;
        b=a;a=next;
    }
    return 2*Math.sqrt(Math.max(0,a*a+b*b-c*a*b))/rate;
}
const expected=[
    [[0,4096,0],[4096,0,0],[0,0,0],[4096,0,0],[4096,0,0]],
    [[4096,0,0],[0,4096,0],[0,0,0],[4096,0,0],[4096,4096,2048]],
    [[0,0,4096],[0,0,4096],[0,0,0],[0,0,4096],[0,0,2048]]
];
const channels=data.channels.map((name,index)=>{
    const wav=readFileSync(join(root,name+".wav"));
    assert.equal(wav.toString("ascii",0,4),"RIFF");
    assert.equal(wav.toString("ascii",8,16),"WAVEfmt ");
    assert.equal(wav.toString("ascii",36,40),"data");
    assert.equal(wav.readUInt32LE(4),wav.length-8);
    assert.equal(wav.readUInt16LE(20),1);
    assert.equal(wav.readUInt16LE(22),1);
    assert.equal(wav.readUInt32LE(24),rate);
    assert.equal(wav.readUInt16LE(34),16);
    assert.equal(wav.readUInt32LE(40),rate*20);
    assert.equal(wav.length,44+rate*20);
    const samples=data.start_seconds.map((s,j)=>data.frequencies.map((f,k)=>{
        const value=magnitude(wav,(s+.5)*rate,f);
        assert.ok(Math.abs(value-data.amplitudes[index][j][k])<.01);
        assert.ok(Math.abs(value-expected[index][j][k])<2);
        return +value.toFixed(2);
    }));
    const peaks=Array.from({length:250},(_,i)=>{
        let peak=0;
        for(let j=0;j<1920;j++)peak=Math.max(peak,Math.abs(wav.readInt16LE(44+2*(i*1920+j))));
        return peak;
    });
    assert.ok(peaks.slice(100,150).every(v=>v===0));
    if(index!==2){
        assert.ok(peaks.slice(150,155).every(v=>v===0));
        assert.ok(peaks[155]>3000);
    }
    return {name,samples,peaks,sha256:createHash("sha256").update(wav).digest("hex"),url:"data:audio/wav;base64,"+wav.toString("base64")};
});
const {version,platform,architecture}=data;
const payload=JSON.stringify({version,platform,architecture,channels}).replaceAll("<","\\u003c");
writeFileSync(join(root,"verified.json"),JSON.stringify({version,platform,architecture,rate,channels:channels.map(({name,samples,sha256})=>({name,samples,sha256}))},null,2));
const html=`<!doctype html><html lang="zh-CN"><meta charset="utf-8"><meta name="viewport" content="width=device-width,initial-scale=1">
<title>Orange Streaming · 混音台核对</title>
<style>
body{margin:0;background:#101923;color:#f0f6ff;font:16px/1.6 system-ui,"Microsoft YaHei",sans-serif}main{max-width:930px;margin:auto;padding:26px 20px}header,nav,.row{display:flex;align-items:center;justify-content:space-between;gap:10px;flex-wrap:wrap}
header{color:#ffb379;letter-spacing:1px;font-size:14px}h1{font-size:32px;margin:24px 0 4px}p,footer,small{color:#b9c9da}section{background:#1b293a;padding:20px;border-radius:16px;margin:16px 0;border:1px solid #33465e}
button{border-radius:9px;background:#22344a;border:1px solid #405773;color:inherit;cursor:pointer;font:inherit;padding:7px 12px;flex:1}button[aria-pressed=true]{background:#95e5ce;color:#0d222a}
button small{display:block;color:inherit}audio{width:100%;margin:14px 0}svg{background:#101923;border-radius:10px;width:100%;display:block;margin-top:16px}
#phase button{padding:5px;font-size:14px;min-width:105px}#read{color:#a3e8cf}table{width:100%;border-collapse:collapse;text-align:right;font-variant-numeric:tabular-nums}td,th{padding:8px 4px;border-bottom:1px solid #354762}td:first-child,th:first-child{text-align:left}
footer,summary,code{font-size:14px}code{word-break:break-all;color:#b4cadc}summary{cursor:pointer}
</style>
<main><header><b>ORANGE STREAMING</b><span id="platform"></span></header>
<h1>试听三路混音结果</h1><p>本次用 440 Hz 模拟麦克风，660 Hz 模拟系统声音，880 Hz 模拟素材。可在同一时间点切换三路文件试听。建议先调低音量。</p>
<section><nav id="bus"></nav>
<svg viewBox="0 0 1000 138" aria-label="每 40 毫秒的音量峰值" role="img"><g id="wave"></g><path id="cursor" d="M0 0V138" stroke="#ffc090" stroke-width="4"/></svg>
<audio id="player" controls preload="metadata"></audio>
<nav id="phase"></nav><p id="read"></p>
<table><thead><tr><th>导出文件</th><th>440 Hz</th><th>660 Hz</th><th>880 Hz</th></tr></thead><tbody id="body"></tbody></table>
<p>表中数值来自实际 WAV 的频率振幅。每段取中间一秒分析。4–6 秒全部静音，6 秒后麦克风延迟 200 毫秒。最后两秒的录制列合入三路声音，素材音量为 50%。</p>
<details><summary>本路文件 SHA-256</summary><code id="hash"></code></details></section>
<footer>三个文件均为 48 kHz 单声道、16 位 PCM，时长 10 秒。混音时未打开实体输入或扬声器，未对外推流。浏览器只用于试听。</footer></main>
<script type="application/json" id="data">${payload}</script>
<script>
const el=id=>document.getElementById(id);
const {version,platform,architecture,channels}=JSON.parse(el("data").textContent);
el("platform").textContent=[platform,architecture,version].join(" · ");
const player=el("player"),labels=["推流","录制","监听"];
const titles=["分路","交换来源","全场静音","麦克风延迟","录制混合"];
let bus=1,phase=0,position=0;
function tabs(id,names,select){
 return names.map((label,i)=>{
   const b=document.createElement("button");b.textContent=label;b.onclick=()=>select(i);el(id).append(b);return b;
 });
}
function mark(buttons,value){buttons.forEach((b,i)=>b.setAttribute("aria-pressed",i===value));}
function update(time){
 position=time;phase=Math.min(4,Math.floor(time/2));
 mark(times,phase);
 el("cursor").setAttribute("transform","translate("+time*100+",0)");
 el("read").textContent=labels[bus]+" · "+time.toFixed(2)+" 秒 · "+titles[phase];
 el("body").replaceChildren();
 channels.forEach((item,i)=>{
   const tr=document.createElement("tr");
   for(const value of [labels[i],...item.samples[phase].map(x=>x.toFixed(2))]){
     const td=document.createElement("td");td.textContent=value;tr.append(td);
   }
   el("body").append(tr);
 });
}
function seek(t){player.pause();player.currentTime=t;update(t);}
function choose(i){
 const saved=position;bus=i;mark(buses,i);player.pause();
 player.src=channels[i].url;
 el("hash").textContent=channels[i].sha256;
 el("wave").replaceChildren();
 channels[i].peaks.forEach((p,n)=>{
    const l=document.createElementNS("http://www.w3.org/2000/svg","path"),v=Math.min(64,1+p/170);
    l.setAttribute("d","M"+(n*4+2)+" "+(69-v)+"v"+(2*v));l.setAttribute("stroke","#83dfc7");l.setAttribute("stroke-width",3);el("wave").append(l);
 });
 seek(saved);
}
const buses=tabs("bus",labels,choose);
const times=tabs("phase",titles.map((name,n)=>(n*2)+"s · "+name),i=>seek(i*2));
player.volume=.2;
player.addEventListener("timeupdate",()=>update(player.currentTime));
choose(1);
</script></html>`;
writeFileSync(join(root,"mixer.html"),html);
console.log("Verified 3 WAV files, 45 frequency measurements, mute and 200 ms delay");
