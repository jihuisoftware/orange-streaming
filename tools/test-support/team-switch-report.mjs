// node tools/test-support/team-switch-report.mjs target/interop/team-scenes-...
import {readFileSync,writeFileSync,mkdtempSync,rmSync} from 'node:fs';
import {tmpdir} from 'node:os';
import {join} from 'node:path';
import {execFileSync} from 'node:child_process';
import assert from 'node:assert/strict';
const TEMPLATE=`<!doctype html><html lang="zh-CN"><meta charset="utf-8"><meta name="viewport" content="width=device-width,initial-scale=1"><title>Orange Streaming · 团队场景切换</title>
<style>body{background:#101923;color:#f6f8fa;font:16px/1.65 "Microsoft YaHei",sans-serif;margin:0}main{max-width:1060px;padding:30px 22px;margin:auto}header,.bar{display:flex;gap:10px;align-items:center;flex-wrap:wrap;justify-content:space-between}header{color:#fbaf78;letter-spacing:1px}h1{font-size:34px;margin:22px 0 4px}p,small,footer{color:#b7c6d7}section{background:#182639;padding:20px;margin:18px 0;border-radius:16px}button{color:#eff6ff;border:1px solid #415570;border-radius:8px;padding:8px 14px;background:#1c2d43;cursor:pointer;font:inherit}button[aria-pressed=true]{color:#0b1e2a;background:#86e3cb}nav{display:flex;gap:8px;flex-wrap:wrap}video{width:100%;max-height:520px;display:block;background:#080d13;border-radius:10px;margin:14px 0}#events button{text-align:left;flex:1;min-width:188px;color:#9ce2d1}#mode{color:#92e5cf}small{display:block;font-size:14px}h2{font-size:20px}footer{font-size:14px}</style>
<main><header><b>ORANGE STREAMING · 0.2.20</b><span>本机双路 RTMP 实测</span></header><h1>主备场景切换</h1><p>从两路独立收流文件回放节点实际发送的画面。选择切换事件，将播放器定位到切换前 0.5 秒。</p><nav id="tabs"></nav><section><div class="bar"><nav><button id="wide">横屏</button><button id="tall">竖屏</button></nav><div id="mode"></div></div><video controls playsinline id="screen" preload="metadata"></video><small id="count"></small><p id="detail"></p><nav id="events"></nav></section>
<footer>所有录像由同一台 Windows 机器上的独立测试进程生成。纯绿色为本次指定的静音备用场景。节点耗时从接收指令到提交首个目标画面，不含网络、工作台轮询和平台缓存。播放位置由浏览器估算，逐帧核对使用 FFmpeg 与 FFprobe。测试结果不代表真实平台或物理双机验收。</footer></main>
<script id="evidence" type="application/json">__DATA__</script>
<script>
const cases=JSON.parse(document.getElementById("evidence").textContent), el=id=>document.getElementById(id),video=el("screen");
let current=0,canvas=0;
const tabs=cases.map((c,i)=>{const b=document.createElement("button");b.textContent=c.name;b.onclick=()=>choose(i,canvas);el("tabs").append(b);return b;});
function choose(i,k){
 current=i;canvas=k;
 tabs.forEach((b,n)=>b.setAttribute("aria-pressed",n===i));el("wide").setAttribute("aria-pressed",k===0);el("tall").setAttribute("aria-pressed",k===1);
 const item=cases[i];video.pause();video.src=item.video[k];
 el("count").textContent=item.frames[k]+" 帧 · 25 fps · "+(k===0?"1280 × 720":"720 × 1280");
 el("detail").textContent=item.note;
 el("events").replaceChildren();
 for(const e of item.changes){
   const b=document.createElement("button");b.textContent=e.mode+" · "+e.time.toFixed(2)+" 秒";
   const info=document.createElement("small");info.textContent="帧序号 "+e.frame+"（从 0 起） · 节点处理 "+e.elapsed+" ms";b.append(info);
   b.onclick=()=>{video.pause();video.currentTime=Math.max(0,e.time-.5);};el("events").append(b);
 }
 update();
}
function update(){
 const c=cases[current];let status=c.initial;
 for(const e of c.changes)if(video.currentTime>=e.time)status=e.mode;
 el("mode").textContent=status+" · "+video.currentTime.toFixed(2)+" 秒";
}
video.addEventListener("timeupdate",update);el("wide").onclick=()=>choose(current,0);el("tall").onclick=()=>choose(current,1);choose(0,0);
</script></html>`;
 const root=process.argv[2];
 if(!root)throw Error('请指定 team-scenes-* 目录');
 const data=JSON.parse(readFileSync(join(root,'result.json'),'utf8'));
 const number=n=>{assert.ok(Number.isSafeInteger(n)&&n>=0);return n};
 const tools=process.env.FFMPEG_BIN??'';
const temp=mkdtempSync(join(tmpdir(),'orange-verify-'));
try {
 const cases=[
 ['host','角色直播','主场景',data.host_switch,'开场为中文讲解。进入备用后停止角色声音，恢复后发送新的中文插播。'],
 ['primary','普通场景','主场景',data.manual,'主场景是无声循环视频，切到静音备用后再恢复。两路的连接编号在切换前后保持不变。'],
 ['backup','节点接管','静音备用',[data.return_after_takeover],`主进程退出约 ${(number(data.observed_sending_after_ms)/1000).toFixed(3)} 秒后，控制端观察到下一代发送。这段录像从接管节点开始发送时算起。`],
 ['default','默认暂停画面','主场景',data.default_switch,'没有配置自定义备用场景。暂停图标与提示文字遮挡主画面，确认后回到主场景。'],
 ['damaged','损坏回退','静音备用',[],'测试库中的主场景故意损坏。节点直接发送备用内容，无法确认恢复主场景。']
 ].map(([prefix,name,initial,events,note])=>{
   const changes=events.map(v=>{assert.equal(v.pending,false);const frame=number(v.sample_48k)/1920;assert.ok(Number.isInteger(frame));return {mode:!v.backup?'主场景':v.custom_backup?'静音备用':'静音暂停画面',frame,time:frame/25,elapsed:number(v.elapsed_ms)}});
   const frames=[0,1].map(n=>number(data[`${prefix}_${n}`]));
   const video=[0,1].map(n=>{
      const src=join(root,`${prefix}-${n}.flv`),mp4=join(temp,`${prefix}-${n}.mp4`);
      execFileSync(join(tools,'ffmpeg.exe'),['-v','error','-nostdin','-n','-i',src,'-c','copy','-movflags','+faststart',mp4]);
      const check=JSON.parse(execFileSync(join(tools,'ffprobe.exe'),['-v','error','-select_streams','v','-count_frames','-show_entries','stream=width,height,nb_read_frames','-of','json',mp4],{encoding:'utf8'})).streams[0];
      assert.equal(+check.nb_read_frames,frames[n]);
      assert.equal(check.width,n?720:1280);assert.equal(check.height,n?1280:720);
      return 'data:video/mp4;base64,'+readFileSync(mp4).toString('base64');
   });
   return {name,initial,note,changes,video,frames}
 });
 const page=TEMPLATE.replace('__DATA__',JSON.stringify(cases));
 writeFileSync(join(root,'switches.html'),page);
 console.log('Verified',cases.length*2,'captures and',cases.reduce((n,c)=>n+c.changes.length,0),'changes');
} finally {
 rmSync(temp,{recursive:true,force:true});
}
