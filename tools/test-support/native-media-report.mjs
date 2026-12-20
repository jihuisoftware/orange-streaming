// node tools/test-support/native-media-report.mjs target/interop/native-media-...
import assert from "node:assert/strict";
import {readFileSync,writeFileSync} from "node:fs";
import {join} from "node:path";
import {fileURLToPath} from "node:url";
const root=process.argv[2];
if (!root) throw Error("请传入原生媒体测试报告目录");
const dir=fileURLToPath(new URL("../../crates/capture/tests/media/",import.meta.url));
const reports=["sync","movie","stereo.mp3","stereo.m4a"].map(name=>JSON.parse(readFileSync(join(root,name+".json"),"utf8")));
const {os,arch,version}=reports[0];
for (const entry of reports){
    assert.equal(entry.os,os);assert.equal(entry.arch,arch);assert.equal(entry.version,version);
    assert.equal(entry.real_output_device,false);
}
const [sync,movie,mp3,m4a]=reports.map(r=>r.measurements);
assert.deepEqual(movie.size,[320,180]);
assert.equal(movie.restart_position,0);
assert.equal(sync.truncated,false);
assert.ok(sync.pairs.length>=15);
const groups=[0,200,-200].map(target=>sync.pairs.filter(p=>Math.abs(p.offset_ms-target)<12));
assert.ok(groups.every(group=>group.length>=4));
for (const {amplitudes,measured_samples} of [mp3,m4a]){
    assert.equal(measured_samples,48000);
    assert.ok(amplitudes[440]>1700&&amplitudes[660]>1600&&amplitudes[1250]<120);
}
const clip=readFileSync(join(dir,"pulses.mp4")).toString("base64");
const payload=JSON.stringify({os,arch,version,sync,movie,mp3,m4a}).replaceAll("<","\\u003c");
const html=`<!doctype html><html lang="zh-CN"><meta charset="utf-8"><meta name="viewport" content="width=device-width,initial-scale=1">
<title>Orange Streaming · 解码核验</title>
<style>
body{background:#101822;color:#f1f5fc;font:16px/1.6 "Microsoft YaHei",sans-serif;margin:0}main{max-width:950px;margin:auto;padding:30px 20px}
header{letter-spacing:1px;color:#ffad73;display:flex;justify-content:space-between;gap:12px;flex-wrap:wrap}
h1{font-size:32px;margin-bottom:0}h2{font-size:19px;margin:0 0 12px}p,small,footer{color:#bdd0e4}section{background:#192638;padding:20px;margin:16px 0;border:1px solid #304058;border-radius:16px}
video{width:100%;display:block;max-height:320px;background:#0c1421;border-radius:9px;margin:0 auto 16px}
nav{display:flex;gap:6px;flex-wrap:wrap;margin:12px 0}button{border-radius:8px;background:#27374d;color:#a7eada;border:1px solid #455870;cursor:pointer;font:inherit;padding:6px 14px;flex:1}
button[aria-pressed=true]{background:#a7eada;color:#10202c}button small{display:block;font-size:12px;color:inherit}
table{border-collapse:collapse;text-align:right;width:100%}th,td{padding:8px 4px;border-bottom:1px solid #35465c}th:first-child,td:first-child{text-align:left}footer{font-size:14px}
</style>
<main><header><b>ORANGE STREAMING</b><span id="machine"></span></header>
<h1>本地音视频解码</h1>
<p>测试片故意安排了同步、声音晚约 200 毫秒、声音早约 200 毫秒三段。选择测量点，视频将定位到闪光前半秒，按播放键可回看。</p>
<section><video controls playsinline preload="metadata" id="video" src="data:video/mp4;base64,${clip}"></video>
<h2 id="title"></h2><nav id="events"></nav><small id="selected"></small>
<p id="transport"></p></section>
<section><h2>立体声合并与采样率转换</h2><p>输入为 44.1 kHz，左声道使用 440 Hz，右声道使用 660 Hz。从合并后的 48 kHz 单声道截取一秒，比较两个原始频率和一个对照频率的振幅。</p>
<table><thead><tr><th>格式</th><th>440 Hz</th><th>660 Hz</th><th>1250 Hz</th></tr></thead><tbody id="music"></tbody></table></section>
<footer>数值来自本机系统解码器。视频控件播放原测试文件，浏览器的播放时序不用于计算。此页仅核对文件和内存里的解码结果，未测量实体扬声器、采集设备或直播平台。</footer></main>
<script type="application/json" id="data">${payload}</script>
<script>
const el=id=>document.getElementById(id);
const {os,arch,version,sync,movie,mp3,m4a}=JSON.parse(el("data").textContent);
const video=el("video");video.volume=0.25;
el("machine").textContent=os+" · "+arch+" · "+version;
el("title").textContent=sync.pairs.length+" 组配对 · "+(sync.duration_ms/1000).toFixed(2)+" 秒";
el("transport").textContent="暂停位置 "+(movie.pause_position/48000).toFixed(2)+" 秒，恢复后再从头播放，位置归零。视频尺寸 "+movie.size.join(" × ")+"。";
const buttons=sync.pairs.map((p,i)=>{
  const b=document.createElement("button"),t=p.flash_sample/48000;
  b.textContent=t.toFixed(2)+"s";
  const desc=document.createElement("small");desc.textContent=Math.abs(p.offset_ms)<12?"同步":(p.offset_ms>0?"晚 ":"早 ")+Math.abs(p.offset_ms).toFixed(0)+"ms";
  b.append(desc);el("events").append(b);
  b.onclick=()=>{buttons.forEach((e,j)=>e.setAttribute("aria-pressed",i===j));video.pause();video.currentTime=Math.max(0,t-.5);
      el("selected").textContent="闪光 "+t.toFixed(3)+" 秒 · 提示音 "+(t+p.offset_ms/1000).toFixed(3)+" 秒 · 声音相对画面 "+p.offset_ms.toFixed(2)+" ms";};
  return b;
});
for(const [label,track] of [["MP3",mp3],["M4A",m4a]]){
 const row=document.createElement("tr");
 for(const text of [label,...[440,660,1250].map(f=>track.amplitudes[f].toFixed(2))]){
  const c=document.createElement("td");c.textContent=text;row.append(c);
 }
 el("music").append(row);
}
</script></html>`;
writeFileSync(join(root,"media.html"),html);
console.log(os,arch,version,groups.map(group=>group.length),"aligned, late, early");
