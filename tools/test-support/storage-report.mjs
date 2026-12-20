// node tools/test-support/storage-report.mjs target/interop/storage-...
import {readFileSync,writeFileSync} from 'node:fs';
import {join} from 'node:path';
import assert from 'node:assert/strict';
const root=process.argv[2];
if(!root)throw Error('请指定 storage-* 测试目录');
const input=readFileSync(join(root,'result.json'),'utf8');
const r=JSON.parse(input);
const rows=readFileSync(join(root,'diagnostics.jsonl'),'utf8').trim().split(/\r?\n/).map(s=>JSON.parse(s));
const runs=rows.filter(s=>s.type==='recording_run').map(s=>s.stats);
assert.deepEqual(runs,r.runs);
assert.equal(runs.length,6);
assert.ok(runs.every(run=>run.closed));
assert.deepEqual(runs.map(run=>run.fault),['queue_packets',null,'reserve','disk_full','disk_full',null]);
const files=rows.filter(s=>s.type==='recording');
assert.equal(files.filter(f=>f.complete).length,r.completed_frames.length);
assert.equal(files.filter(f=>!f.complete).length,r.recovered_frames.length);
assert.ok(files.every(f=>!f.expired));
const stages=['写入停顿','切换目录','低于预留值','MP4 写满','FLV 写满','重新录制'];
const outcomes={queue_packets:'队列满后停止',reserve:'保留两段并停止',disk_full:'最后一段未完成',null:'正常收尾'};
const count=n=>{assert.ok(Number.isSafeInteger(n)&&n>=0);return n;};
const stat=(label,value)=>`<article><small>${label}</small><b>${value}</b></article>`;
const line=(v,i)=>{
 const warn=v.fault!==null;
 const percentage=Math.min(100,count(v.peak_queued_packets)/192*100);
 return `<tr><td>${i+1}　${stages[i]}</td><td>${count(v.parts)}</td><td>${count(v.max_write_ms)} ms</td><td>${count(v.peak_queued_packets)} 包<div class="meter"><span style="width:${percentage}%"></span></div></td><td>${(count(v.peak_queued_bytes)/1024).toFixed(1)} KiB</td><td class="${warn?'warn':'ok'}">${outcomes[v.fault]}</td></tr>`;
};
const targets=rows.filter(v=>v.type==='destination');
assert.equal(targets.length,2);
for(const v of targets){
 assert.equal(v.retries,0);
 assert.equal(v.quality.skipped_frames,0);
 assert.equal(v.quality.lagged_packets,0);
}
const html=`<!doctype html><html lang="zh-CN"><meta charset="utf-8"><meta name="viewport" content="width=device-width, initial-scale=1"><title>Orange Streaming · 录像故障复验</title>
<style>body{font:16px/1.65 "Microsoft YaHei",sans-serif;background:#101925;color:#f0f6fc;margin:0}main{max-width:970px;margin:auto;padding:36px 24px}h1{font-size:32px;margin:18px 0 8px}h2{font-size:19px;margin:0}p,small,footer{color:#b5c7dc}header,.warn{color:#ffb86f}.ok{color:#7ee6cd}header{letter-spacing:2px}section,article{padding:20px;background:#18273a;border:1px solid #31425b;border-radius:14px;margin:18px 0;overflow:auto}.stats{display:grid;grid-template-columns:repeat(auto-fit,minmax(185px,1fr));gap:12px}article{margin:0}b{font-size:25px;display:block}table{width:100%;text-align:right;white-space:nowrap;border-collapse:collapse;margin:12px 0}td,th{border-bottom:1px solid #34455e;padding:10px}th:first-child,td:first-child{text-align:left}th{font-size:14px;color:#b5c7dc}.meter{margin-left:auto;margin-top:4px;background:#2c4059;width:100px;height:5px}.meter span{display:block;background:#ffb86f;height:100%}</style>
<main><header>ORANGE STREAMING　/　WINDOWS X64</header><h1>录像故障隔离</h1>
<p>同一场 720p25 测试节目，六次录制。测试程序模拟磁盘故障，实际编码、写入文件并向两个本机接收器发送节目。</p>
<div class="stats">${stat('横屏 / 竖屏连续视频帧',r.streams.map(count).join(' / '))}${stat('完整可解码分段',count(r.completed_frames.length))}${stat('另存恢复副本',count(r.recovered_frames.length))}${stat('两路网络重试合计','0 次')}</div>
<section><h2>写入过程</h2><table><tr><th>场景</th><th>分段</th><th>最慢写入</th><th>队列峰值</th><th>待写峰值</th><th>结果</th></tr>${runs.map(line).join('')}</table>
<p>第一次录制停顿 ${count(r.max_write_ms)/1000} 秒。测试观察到 ${count(r.warning_packets)} 个包等待写入时，写入线程已忙碌 ${count(r.warning_busy_ms)} ms。队列最多保留 ${count(r.peak_packets)} 个包。改选其他目录后，新任务与旧任务的收尾相互独立。</p>
<p>第三次录制设置 ${count(r.reserve_mib)} MiB 预留值，模拟剩余 ${count(r.simulated_free_mib)} MiB。低空间停止时未清理已有完整文件。</p></section>
<section><h2>回放与恢复</h2><p>完整分段各自解码的帧数为 ${r.completed_frames.map(count).join('、')}。两个部分写入的文件另存副本后分别解出 ${r.recovered_frames.map(count).join('、')} 帧。恢复前后原件字节一致。最后一次录制执行三轮暂停与恢复。</p></section><footer>使用 FFmpeg 与 FFprobe 核对实际文件、关键帧和时间戳。测试不包含物理磁盘写满、断电、真实平台或设备拔插。</footer></main></html>`;
writeFileSync(join(root,'report.html'),html);
console.log('report.html',runs.length,files.length);
