// Compare the independent worker's in-memory monitor with real receiver
// frames. Inputs are the controlled RTMP fixtures from production/tests.rs.
import assert from "node:assert/strict";
import { readFileSync,writeFileSync,readdirSync } from "node:fs";
import { join } from "node:path";
import { execFileSync } from "node:child_process";
const base=process.argv[2],probe=process.argv[3];
if(!base)throw Error("请传入独立输出测试目录，以及可选的窗口自检目录");
const dir=join(base,"dual");
const c=JSON.parse(readFileSync(join(dir,"result.json"),"utf8"));
assert.equal(c.loopback,true);
assert.equal(c.fps,30);
const tool=join(process.env.FFMPEG_BIN??"",process.platform==="win32"?"ffmpeg.exe":"ffmpeg");
function read(file,filter,png=false){
    return execFileSync(tool,["-v","error","-xerror","-nostdin","-i",join(dir,file),"-an","-vf",filter,
        "-frames:v","1","-pix_fmt","rgb24",...(png?["-c:v","png","-f","image2pipe"]:["-f","rawvideo"]),"-"],{maxBuffer:2*1024*1024});
}
function url(png){return "data:image/png;base64,"+png.toString("base64");}
const frames=[
    ["wide","横屏测试",false],["tall","竖屏测试",true],["covered","静音备用",true],
    ["restored","恢复画面",false],["cut","淡化完成",false],
].map(([id,name,tall])=>{
    const sample=c.monitor[id];
    assert.ok(Number.isSafeInteger(sample)&&sample>=0&&sample%1600===0);
    const frame=sample/1600;
    const input=tall?"tall.flv":"wide.flv";
    const preview="monitor-"+id+".png";
    const filter="select=eq(n\\,"+frame+"),";
    const size=tall?[180,320]:[320,180];
    const scale="scale="+size.join(":")+":flags=area";
    const original=readFileSync(join(dir,preview));
    assert.deepEqual([original.readUInt32BE(16),original.readUInt32BE(20)],size);
    const a=read(preview,"null");
    const b=read(input,filter+scale);
    assert.equal(a.length,size[0]*size[1]*3);assert.equal(b.length,a.length);
    const mean=a.reduce((sum,v,i)=>sum+Math.abs(v-b[i]),0)/a.length;
    assert.ok(mean<12,"unexpected difference in "+name+": "+mean);
    return {id,name,tall,sample,frame,size,mean,source:url(original),receiver:url(read(input,filter+scale,true))};
});
const {wide,tall,covered,restored,cut}=c.monitor;
assert.ok(wide<=tall&&tall<c.cover&&covered>=c.cover&&covered<c.restore&&restored>=c.restore&&restored<c.cut&&cut>=c.cut);
const checks=[];
if(probe){
    for(const name of readdirSync(probe).filter(n=>/^final-\d+\.json$/.test(n)).sort()){
        const q=JSON.parse(readFileSync(join(probe,name),"utf8"));
        assert.equal(q.version,c.version);assert.equal(q.os,c.os);assert.equal(q.arch,c.arch);
        assert.ok(q.shared&&q.reattached&&q.released&&q.error===null);
        assert.ok(q.detached_ms>=700&&q.background_frames>=2);
        for(let n=0;n<2;n++){
            assert.ok(q.samples[n]>=3&&q.motion_px[n]>=Math.floor([q.before,q.after][n][0]/5));
            assert.ok(q.after[n]>q.before[n]*1.125);
        }
        checks.push({before:q.before,after:q.after,elapsed:q.elapsed_ms,detached:q.detached_ms,changes:q.background_frames});
    }
    assert.ok(checks.length>0);
}
const info={version:c.version,os:c.os,arch:c.arch,checks};
writeFileSync(join(base,"monitor.json"),JSON.stringify({...info,frames:frames.map(({source,receiver,...m})=>m)},null,2));
const data=JSON.stringify({...info,frames}).replaceAll("<","\\u003c");
const page=`<!doctype html><html lang="zh-CN"><meta charset="utf-8"><meta name="viewport" content="width=device-width,initial-scale=1">
<title>Orange Streaming · 节目监看与收流对比</title>
<style>
*{box-sizing:border-box}body{color:#f1f6ff;background:#111a25;font:16px/1.62 system-ui,"Microsoft YaHei",sans-serif;margin:0}main{max-width:1040px;margin:auto;padding:34px 22px}
header,nav,.row{display:flex;justify-content:space-between;align-items:center;gap:10px;flex-wrap:wrap}
header{font-size:14px;color:#ffac78;letter-spacing:1px}h1{font-size:31px;margin:20px 0 4px}h2{font-size:19px;margin:0 0 8px}
section{background:#192738;border:1px solid #32445b;border-radius:15px;padding:19px;margin:18px 0;overflow:auto}p,footer,small{color:#bbccdf}
button{color:inherit;background:#23354b;border:1px solid #475d77;border-radius:9px;padding:8px 14px;cursor:pointer;flex:1;font:inherit;white-space:nowrap}
button[aria-pressed=true]{background:#94e3cc;color:#12252b}figure{flex:1;min-width:230px;margin:12px 0}figcaption{color:#a4e4d3}
img{margin-top:6px;display:block;width:100%;height:300px;object-fit:contain;background:#0b131f;border-radius:10px}
table{width:100%;border-collapse:collapse;white-space:nowrap;text-align:right;font-variant-numeric:tabular-nums}td,th{padding:9px;border-bottom:1px solid #35465a}td:first-child,th:first-child{text-align:left}footer{font-size:14px}
</style><main><header><b>ORANGE STREAMING</b><span id="version"></span></header>
<h1>节目监看与收流对比</h1><p>按节目采样点定位到 30 fps 收流文件中的同一帧。切换五个画面，比较媒体进程送出的监看图与独立接收端解码后的图像。</p>
<nav id="switches"></nav><section>
<div class="row"><figure><figcaption>媒体进程 · 编码前监看</figcaption><img id="before" alt="监看图"></figure>
<figure><figcaption>本机 RTMP 接收器 · 解码后</figcaption><img id="after" alt="解码图"></figure></div>
<div class="row"><strong id="position"></strong><span id="difference"></span></div>
<small>帧序号从 0 起算。将收流画面缩小到监看图尺寸，取每个 RGB 分量绝对差的平均值，范围 0–255。这个读数只描述图像差异。</small></section>
<section id="proof" hidden><h2>窗口共享采集自检</h2><p>预览断开期间，独立节目进程继续处理色条。重接后核对相同的采集实例，再放大窗口并检查资源释放。</p>
<table><thead><tr><th>轮次</th><th>窗口尺寸变化</th><th>断开 ms</th><th>后台标记变化</th><th>检查耗时 ms</th></tr></thead><tbody id="rows"></tbody></table></section>
<footer>窗口自检和双路推流使用独立测试流程。仅检查本机合成信号，未对平台观看、实体摄像头或另一操作系统作出判定。</footer></main>
<script type="application/json" id="data">${data}</script>
<script>
const el=id=>document.getElementById(id);
const {os,arch,version,frames,checks}=JSON.parse(el("data").textContent);
el("version").textContent=os+" · "+arch+" · "+version;
function show(i){
 const f=frames[i];buttons.forEach((b,k)=>b.setAttribute("aria-pressed",k===i));
 el("before").src=f.source;el("after").src=f.receiver;
 el("position").textContent=(f.tall?"竖屏":"横屏")+" · 序号 "+f.frame+" · "+(f.sample/48000).toFixed(3)+" 秒";
 el("difference").textContent="RGB 平均绝对差 "+f.mean.toFixed(2);
}
const buttons=frames.map((f,i)=>{
 const b=document.createElement("button");b.textContent=f.name;b.onclick=()=>show(i);el("switches").append(b);return b;
});
checks.forEach((q,i)=>{
 const r=document.createElement("tr");
 for(const v of [i+1,q.before.join(" × ")+" → "+q.after.join(" × "),q.detached,q.changes,q.elapsed]){
   const td=document.createElement("td");td.textContent=v;r.append(td);
 }
 el("rows").append(r);
});
el("proof").hidden=!checks.length;show(0);
</script></html>`;
writeFileSync(join(base,"monitor.html"),page);
console.log("Window checks",checks.length,"matched output frames",frames.map(f=>[f.id,f.frame,f.mean.toFixed(2)]));
