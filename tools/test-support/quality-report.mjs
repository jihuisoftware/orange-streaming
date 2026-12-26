// node tools/test-support/quality-report.mjs target/interop/sync-timeline-...
// Reads only numeric measurements. No media, hostnames, tokens or logs are embedded.
import {existsSync, readFileSync, writeFileSync} from "node:fs";
import {join} from "node:path";
const root=process.argv[2];
if(!root) throw Error("请指定包含 metrics.jsonl 的本机测试目录");
const optional=name=>existsSync(join(root,name))?JSON.parse(readFileSync(join(root,name),"utf8")):null;
const rows=readFileSync(join(root,"metrics.jsonl"),"utf8").split(/\r?\n/).slice(0,-1).filter(Boolean).map(line=>JSON.parse(line));
if(!rows.length) throw Error("尚无完整采样，请稍后再试");
const result=optional("result.json"),run=optional("run.json");
const first=rows[0],last=rows.at(-1);
const wide=r=>r.wide??r.healthy,tall=r=>r.tall??r.other;
const numeric=n=>typeof n==="number"&&Number.isFinite(n);
const fmt=(v,n=1)=>numeric(v)?v.toFixed(n):"—";
const clock=ms=>[ms/3600000,ms/60000%60,ms/1000%60].map(t=>Math.floor(t).toString().padStart(2,"0")).join(":");
const time=result?.wall_ms??result?.elapsed_ms??last.at_ms;
if(!numeric(time)||!rows.every(r=>numeric(r.at_ms)&&numeric(r.process.rss_bytes)))throw Error("无效的指标");
const fault=result?.sender_gap;
const peak=Math.max(...rows.map(r=>r.process.peak_rss_bytes))/1048576;
const core=(last.process.cpu_ms-first.process.cpu_ms)*100/(last.at_ms-first.at_ms);
const readings=optional("process-minutes.json");
let resourceDetail="";
if(Array.isArray(readings)&&readings.length){
 const measured=readings.reduce((n,r)=>n+r.measured_ms,0);
 const cpu=readings.reduce((n,r)=>n+r.cpu_us,0);
 const memory=n=>numeric(n)?fmt(n/1048576):"—";
 const lines=readings.map(r=>`<tr><td>${fmt(r.minute+1,0)}</td><td>${fmt(r.samples,0)}</td><td>${fmt(r.missing,0)}</td><td>${fmt(r.measured_ms/1000)}</td><td>${fmt(r.cpu_us/(r.measured_ms*10))}</td><td>${memory(r.rss_bytes)}</td><td>${memory(r.peak_rss_bytes)}</td><td>${memory(r.peak_dedicated_bytes)}</td><td>${memory(r.graphics?.peak_local_bytes)}</td><td>${memory(r.graphics?.peak_nonlocal_bytes)}</td><td>${r.graphics?fmt(r.graphics.over_budget_samples,0)+"/"+fmt(r.graphics.samples,0):"—"}</td><td>${fmt(r.longest_gap_ms,0)}</td></tr>`).join("");
 resourceDetail=`<section><h2>场次记录中的媒体进程资源</h2>
 <p>有效观测 ${fmt(measured/1000)} 秒，平均 CPU ${fmt(cpu/(10*measured))}%。按进程自行采样计算，采样起止时间与独立测试程序略有差异。内存单位为 MiB，未取得的显存读数用破折号表示。GPU 本地段可能使用系统内存，不应与专用显存或进程内存相加。</p>
 <div style="max-height:340px;overflow:auto"><table><tr><th>分钟</th><th>采样</th><th>缺失</th><th>已测秒数</th><th>CPU %</th><th>末次内存</th><th>内存峰值</th><th>专用显存峰值</th><th>GPU 本地段峰值</th><th>GPU 非本地段峰值</th><th>超预算/采样</th><th>最长间隔 ms</th></tr>${lines}</table></div></section>`;
}
const labels=["#69dbbd","#ffb86f"];
function chart(series,min,max,unit){
 const x=t=>72+t/Math.max(1,time)*798,y=v=>18+(max-v)*118/(max-min);
 const axis=[min,(min+max)/2,max].map(v=>`<text x="60" y="${y(v)+4}" text-anchor="end">${fmt(v)}</text><path d="M72 ${y(v)}H870" stroke="#354356"/>`).join("");
 const ticks=[0,.25,.5,.75,1].map((v,i)=>`<text x="${x(time*v)}" y="160" text-anchor="${i===0?"start":i===4?"end":"middle"}">${clock(time*v)}</text>`).join("");
 const paths=series.map((f,index)=>{
  let active=false,d="";
  for(const row of rows){
    const v=f(row);
    if(!numeric(v)){active=false;continue;}
    d+=(active?"L":"M")+fmt(x(row.at_ms))+","+fmt(y(Math.max(min,Math.min(max,v))));
    active=true;
  }
  return `<path d="${d}" fill="none" stroke="${labels[index]}" stroke-width="2" stroke-linejoin="round"/>`;
 }).join("");
 const gap=fault&&numeric(fault.start_ms)&&numeric(fault.end_ms)?`<rect x="${x(fault.start_ms)}" y="18" height="118" width="${x(fault.end_ms)-x(fault.start_ms)}" fill="#f17873" opacity=".22"/>`:"";
 return `<svg viewBox="0 0 890 175" role="img" aria-label="${unit}"><text x="14" y="12">${unit}</text>${gap}${axis}${ticks}${paths}</svg>`;
}
const card=(label,value)=>`<div><small>${label}</small><b>${value}</b></div>`;
const route=(label,read,i)=>{
 const q=read(last),decoded=Array.isArray(result?.receivers)?result.receivers[i]:(i?result?.after:result?.healthy);
 return `<tr><th>${label}</th><td>${fmt(q?.retries,0)}</td><td>${fmt(q?.queue_peak,0)}</td><td>${fmt(q?.skipped_frames,0)}</td><td>${fmt(q?.lagged_packets,0)}</td><td>${fmt(decoded?.video_frames??decoded?.video_packets,0)}</td><td>${fmt(decoded?.audio_packets,0)}</td></tr>`;
};
let details="";
function durationRow(name,span){
    if(!span || ![span.duration_ms,span.longest_ms,span.periods].every(n=>Number.isSafeInteger(n)&&n>=0))return "";
    return `<tr><th>${name}</th><td>${fmt(span.duration_ms/1000,3)}</td><td>${fmt(span.longest_ms/1000,3)}</td><td>${fmt(span.periods,0)}</td></tr>`;
}
const avRow=durationRow("两路均有音画",result?.av_overlap);
const byteRow=durationRow("两路有字节进展",result?.send_overlap);
const sending=byteRow||avRow ? `<section><h2>本机双路同时发送</h2>
<table><tr><th>统计依据</th><th>累计 s</th><th>最长连续 s</th><th>段数</th></tr>${avRow}${byteRow}</table>
<small>${avRow?"音画时长取四条音视频轨道发包时段的交集，字节进展按周期上报统计。":"缺少分轨发包记录，无法推算音画共同持续时间。"}两项均需另行核验实际播放。</small></section>` : "";
let receiverDetail="";
const receiverLogs=optional("receiver-logs.json");
if(Array.isArray(receiverLogs)&&receiverLogs.length===2){
 const times=receiverLogs.map((r,i)=>{
  const delta=r?.first_us_from_shutdown;
  const label=numeric(delta)?(r.before_shutdown?"下播前 ":"下播后 ")+fmt(Math.abs(delta)/1000,3)+" ms":"—";
  return `<tr><th>${i?"竖屏":"横屏"}</th><td>${fmt(r?.demux_io_errors,0)}</td><td>${label}</td></tr>`;
 }).join("");
 receiverDetail=`<section><h2>接收端日志与下播</h2><table><tr><th>接收端</th><th>解复用 I/O 告警</th><th>首次读到告警</th></tr>${times}</table><small>以发出下播请求为零点。记录的是读取 FFmpeg 日志的时刻。判断收流质量还需对照包时间戳、解码和观看结果。</small></section>`;
}
if(fault){
 const sections=result.minutes.map(m=>`<tr><td>${clock(m.minute*60000)}</td><td>${fmt(m.pairs,0)}</td><td>${fmt(m.median_ms)}</td><td>${fmt(m.abs_p95_ms)}</td><td>${fmt(m.beyond_100ms,0)}</td><td>${fmt(m.missed,0)}</td></tr>`).join("");
 details=`<section><h2>第三分钟的偏差</h2><p>在第 123 秒后主动延后 160 ms 提示音。快检的绝对偏差 P95 为 ${fmt(result.quick_p95_ms)} ms，完整文件为 ${fmt(result.full_p95_ms)} ms。下表使用原生检测数据，另用独立解码器核对音画事件。</p><table><tr><th>起点</th><th>配对</th><th>中位 ms</th><th>P95 ms</th><th>超过 100 ms</th><th>缺失估计</th></tr>${sections}</table></section>`;
}else if(Array.isArray(result?.receivers)){
 details=`<section><h2>接收端同步测量</h2><table><tr><th>接收端</th><th>配对</th><th>绝对 P95 ms</th><th>首个 ms</th><th>末个 ms</th><th>前后段变化 ms</th></tr>${result.receivers.map((r,i)=>`<tr><th>${i?"竖屏":"横屏"}</th><td>${fmt(r.measurements,0)}</td><td>${fmt(r.abs_p95_ms,2)}</td><td>${fmt(r.first_ms,2)}</td><td>${fmt(r.last_ms,2)}</td><td>${fmt(r.change_ms,2)}</td></tr>`).join("")}</table></section>`;
}
// A sample is a wall-clock observation. A decoded minute belongs to the
// receiver's media timeline and can differ after an encoder stall.
let inspect="";
if(run){
 const data=rows.filter(r=>numeric(r.fps)&&wide(r)&&tall(r)).map(r=>[
  r.at_ms,r.frame,r.fps,wide(r).video_fps,tall(r).video_fps,
  wide(r).skipped_frames,tall(r).skipped_frames,r.process.rss_bytes/1048576
 ].map(n=>numeric(n)?n:null));
 const low=data.flatMap((row,i)=>row[2]<24?[i]:[]);
 const minIndex=data.reduce((a,v,i)=>v[2]<data[a][2]?i:a,0);
 const warm=rows.filter(r=>r.at_ms>=60000);
 const growth=warm.length>1?(warm.at(-1).process.rss_bytes-warm[0].process.rss_bytes)/1048576:null;
 if(data.length)inspect+=`<section><h2>节目帧率与资源采样</h2>
 <p>共 ${data.length} 个双路有效采样，${low.length} 个低于 24 fps，最低 ${fmt(data[minIndex][2],2)} fps。首分钟后至末次采样，工作集变化 ${fmt(growth,2)} MiB。</p>
 ${chart([r=>r.fps],0,32,"fps")}
 <label for="row">按发送端观测时间查看</label>
 <input id="row" style="width:100%;accent-color:#69dbbd" type="range" min="0" max="${data.length-1}" value="${minIndex}">
 <nav id="jump"></nav><p id="reading" aria-live="polite"></p>
 <small>点击时刻可查看低于 24 fps 的读数。这里的帧率是采样时的节目统计，不能用它推断收流端丢帧数。</small>
 <script>
 const samples=${JSON.stringify(data)},jump=document.getElementById("jump"),slider=document.getElementById("row");
 const stamp=ms=>[ms/3600000,ms/60000%60,ms/1000%60].map(n=>String(Math.floor(n)).padStart(2,"0")).join(":");
 const field=n=>n==null?"—":n.toFixed(2);
 function showSample(){
   const [t,id,rate,w,h,d,e,rss]=samples[Number(slider.value)];
   document.getElementById("reading").textContent=stamp(t)+"  ·  帧 "+id+"  ·  节目 "+field(rate)+" fps  ·  横屏 "+field(w)+" fps  ·  竖屏 "+field(h)+" fps  ·  累计漏帧 "+d+" / "+e+"  ·  "+field(rss)+" MiB";
 }
 for(const i of ${JSON.stringify(low)}){
  const btn=document.createElement("button");
  btn.textContent=stamp(samples[i][0]);btn.onclick=()=>{slider.value=i;showSample()};jump.append(btn);
 }
 slider.oninput=showSample;showSample();
 </script></section>`;
 if(Array.isArray(result?.receivers)){
    const reports=[0,1].map(i=>optional("out"+i+".sync.json"));
    const verified=reports.every((report,i)=>report&&Array.isArray(report.minutes)&&Array.isArray(report.pairs)&&
        report.pairs.length===result.receivers[i]?.measurements&&report.abs_p95_ms===result.receivers[i]?.abs_p95_ms&&
        report.minutes.reduce((sum,m)=>sum+m.pairs,0)===report.pairs.length);
    if(verified){
     const minuteRows=reports.flatMap((r,i)=>r.minutes.map(m=>({...m,i}))).sort((a,b)=>a.minute-b.minute||a.i-b.i);
     const bad=m=>m.missed>0||m.beyond_100ms>0;
     const items=minuteRows.map(m=>`<tr${bad(m)?' style="color:#ffbc90"':''}><td>${clock(m.minute*60000)}</td><td>${m.i?"竖屏":"横屏"}</td><td>${fmt(m.pairs,0)}</td><td>${fmt(m.median_ms,2)}</td><td>${fmt(m.abs_p95_ms,2)}</td><td>${fmt(m.beyond_100ms,0)}</td><td>${fmt(m.missed,0)}</td></tr>`).join("");
     inspect+=`<section><details><summary>按收流时间查看每分钟音画偏差 · ${minuteRows.filter(bad).length} 条有超限或缺失</summary>
     <small>独立解码两路文件。正值表示声音晚于闪光。以媒体时间分组，首尾可能不足一分钟。</small>
     <div style="max-height:440px;overflow:auto"><table><thead><tr><th>起点</th><th>画幅</th><th>配对</th><th>中位 ms</th><th>绝对 P95 ms</th><th>超 100 ms</th><th>缺失估计</th></tr></thead><tbody>${items}</tbody></table></div></details></section>`;
    }else inspect+='<section>缺少逐分钟测量，或分项与总表不一致。请核对原始收流数据。</section>';
 }
}
const audit=optional("audit.json");
if(result && run && audit && audit.version===run.worker_version && audit.seconds===result.verified_seconds
    && audit.wall_ms===result.wall_ms && Array.isArray(audit.outputs) && audit.outputs.length===2
    && audit.outputs.every((q,i)=>q.video_frames===result.receivers[i].video_frames && q.measurements===result.receivers[i].measurements)){
    const io=audit.outputs.reduce((n,o)=>n+o.demux_io_errors,0);
    details+=`<section><h2>文件时长与接收日志</h2>
    <p>观测区间 ${fmt(audit.wall_ms/1000,3)} 秒，视频时长按解码帧数和节目帧率计算。区间差包含起播和调度时间，不能作为音画偏差或平台播放延迟。</p>
    <table><tr><th>画幅</th><th>视频时长 s</th><th>区间差 s</th><th>最大绝对偏差 ms</th><th>解复用 I/O 错误</th></tr>
    ${audit.outputs.map((q,i)=>`<tr><th>${i?"竖屏":"横屏"}</th><td>${fmt(q.media_duration_ms/1000,3)}</td><td>${fmt(q.wall_minus_video_ms/1000,3)}</td><td>${fmt(q.max_abs_ms,2)}</td><td>${fmt(q.demux_io_errors,0)}</td></tr>`).join("")}</table>
    ${io?`<p>接收器的原始日志中共有 ${fmt(io,0)} 条解复用 I/O 错误。请一并核对 out0.log、out1.log 和停止记录。文件解码和时间戳检查已单独完成。</p>`:""}</section>`;
}
const status=result?"已取得核验结果":existsSync(join(root,"stopped.txt"))?"提前停止":"阶段快照 · 尚无完整核验结果";
const page=`<!doctype html><html lang="zh-CN"><meta charset="utf-8"><meta name="viewport" content="width=device-width,initial-scale=1"><title>Orange Streaming · 双路本机测试</title>
<style>body{margin:0;color:#ebf2fa;background:#101925;font:15px/1.68 "Microsoft YaHei",sans-serif}main{max-width:970px;margin:auto;padding:32px 20px}header{color:#ffb86f;letter-spacing:2px}h1{font-size:32px;margin:24px 0 0}h2{font-size:19px;margin:0}section,.cards div{background:#192638;border:1px solid #304058;border-radius:14px;padding:18px;margin:14px 0;overflow:auto}small,p,footer{color:#b1c1d6}b{display:block;font-size:23px}strong{color:#69dbbd}em{color:#ffb86f;font-style:normal}.cards{display:grid;grid-template-columns:repeat(auto-fit,minmax(170px,1fr));gap:12px}table{width:100%;border-collapse:collapse;white-space:nowrap;text-align:right}th,td{padding:8px;border-bottom:1px solid #354356}th:first-child,td:first-child{text-align:left}svg{display:block;width:100%;min-width:590px}text{fill:#bccade;font:12px sans-serif}button{background:#22384f;color:#ffd69c;border:1px solid #47617c;border-radius:8px;padding:6px 10px;margin:4px;cursor:pointer}summary{cursor:pointer;color:#69dbbd}thead{position:sticky;top:0;background:#192638}</style>
<main><header>ORANGE STREAMING　 /　 WINDOWS X64</header><h1>${run?"双路持续发送":"单路中断与恢复"}</h1><p>${status} · 单机测试色条 · 720p25 · 两个本机 RTMP 接收器${run?` · 版本 ${/^\d+\.\d+\.\d+$/.test(run.worker_version)?run.worker_version:"未记录"} · 计划 ${clock(run.duration_seconds*1000)}`:""}</p>
<div class="cards">${card("已观测时长",clock(time))}${card("媒体进程工作集峰值",fmt(peak)+" MiB")}${card("平均 CPU · 单核等效",fmt(core)+"%")}${card("资源采样",rows.length+" 次")}</div>
<section><h2>每路发送帧率</h2><p><strong>横屏</strong>　<em>竖屏</em>　${fault?`红色区间为竖屏中断，首次报错到重新发送 ${fmt((fault.end_ms-fault.start_ms)/1000,3)} 秒。接收器重启后 ${fmt(result.receiver_restart_to_data_ms/1000,3)} 秒观测到数据。`:"无读数的时段留空。"}</p>${chart([r=>wide(r)?.video_fps,r=>r.other_state&&r.other_state!=="sending"?undefined:tall(r)?.video_fps],0,32,"fps")}
<table><tr><th>画幅</th><th>重试</th><th>队列峰值</th><th>漏帧</th><th>积压丢包</th><th>视频包</th><th>音频包</th></tr>${route("横屏",wide,0)}${route("竖屏",tall,1)}</table>
<small>重试、队列和丢包为最后一次轮询所见的累计值。${fault?"竖屏音视频包只统计恢复后文件。":""}破折号表示尚无数据。</small></section>
<section><h2>媒体进程工作集</h2>${chart([r=>r.process.rss_bytes/1048576],0,Math.max(32,Math.ceil(peak/16)*16),"MiB")}<small>外部测试程序以句柄采样。CPU 以进程用户态和内核态时间之和除以采样间隔计算。该采样未测量显存。</small></section>
${sending}${receiverDetail}${resourceDetail}
${details}${inspect}<footer>本机控制接收端的观测只代表本次运行，真实平台、设备和多节点耐久需要独立核验。该页面为生成时的静态快照。</footer></main></html>`;
writeFileSync(join(root,"report.html"),page);
console.log(JSON.stringify({status,samples:rows.length,seconds:time/1000,peakMiB:peak,singleCorePercent:core,wide:wide(last),portrait:tall(last)}))
