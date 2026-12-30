// Render only the fixed, locally generated native_scene_exchange fixture.
import assert from "node:assert/strict";
import { createHash } from "node:crypto";
import { readFileSync, writeFileSync } from "node:fs";
import { join } from "node:path";

const root = process.argv[2];
if (!root) throw Error("请传入包含 send、edit、verify 的目录");
const actors = ["orange-duck", "copper-fox", "studio-fox", "seed-san"];
const labels = ["小橘 · 2D", "赤栗 · GLB", "榛果 · GLB", "Seed-san · VRM"];
const reports = ["send","edit","verify"].map(stage => {
    const dir = join(root,stage);
    const data = JSON.parse(readFileSync(join(dir, "result.json"),"utf8"));
    const bundle = readFileSync(join(dir,"studio.orange-scene"));
    assert.equal(data.stage,stage);
    assert.equal(data.sha256,createHash("sha256").update(bundle).digest("hex"));
    assert.equal(data.camera_bound,false);
    assert.equal(data.camera_is_placeholder,true);
    assert.equal(data.hidden_video_decoded,false);
    assert.equal(bundle.subarray(0,8).toString(),"ORSCENE2");
    const json = bundle.subarray(12,12+bundle.readUInt32LE(8));
    assert.deepEqual(JSON.parse(json),data.scene);
    assert.equal(data.scene.layers.length,9);
    const camera = data.scene.layers[7];
    assert.equal(camera.input.source,"camera");
    assert.equal(camera.video_delay_ms,120);
    assert.deepEqual(camera.capture_size,[1280,720]);
    assert.equal(camera.input.standby_on_loss,true);
    assert.deepEqual(camera.masks,[{x:50,y:20,w:250,h:120}]);
    assert.ok(!("target" in camera.input));
    assert.deepEqual(data.actors.map(a=>a.id),actors);
    const images = actors.map((id,index) => ["wide","tall"].map((name,k)=>{
        const file = (index?id+"-":"")+name+".png";
        assert.equal(data.actors[index].files[k],file);
        const png = readFileSync(join(dir,file));
        assert.equal(png.subarray(0,8).toString("hex"),"89504e470d0a1a0a");
        assert.equal(png.readUInt32BE(16),k?720:1280);
        assert.equal(png.readUInt32BE(20),k?1280:720);
        return "data:image/png;base64,"+png.toString("base64");
    }));
    return {stage, images, scene:data.scene, sha256:data.sha256, os:data.os, arch:data.arch, version:data.version};
});
const [first,edited,last] = reports;
const expected = structuredClone(first.scene);
expected.layers[6].input.text = "你好，欢迎回到直播间";
expected.layers[7].portrait.crop = {x:80,y:50,w:810,h:900};
expected.layers[8].landscape.bounds.x = 540;
assert.deepEqual(expected,edited.scene);
assert.deepEqual(expected,last.scene);
assert.equal(edited.sha256,last.sha256);
assert.notEqual(first.sha256,last.sha256);
const payload = JSON.stringify({labels,reports}).replaceAll("<","\\u003c");

const html = `<!doctype html><html lang="zh-CN"><meta charset="utf-8">
<meta name="viewport" content="width=device-width,initial-scale=1">
<title>Orange Streaming · 场景移交实测</title>
<style>
*{box-sizing:border-box}body{margin:0;background:#101822;color:#f2f5fa;font:16px/1.6 system-ui,"Microsoft YaHei",sans-serif}
main{max-width:1080px;padding:30px 22px;margin:auto}header,nav,section{display:flex;align-items:center;justify-content:space-between;gap:10px;flex-wrap:wrap}
header{color:#ffb47b;font-size:14px;letter-spacing:1px}h1{font-size:32px;margin:22px 0 4px}p,footer,small{color:#bbccdc}
article{background:#1a2839;border:1px solid #304257;border-radius:16px;padding:18px;margin:18px 0}
button{font:inherit;color:inherit;background:transparent;border:1px solid #49617a;border-radius:9px;padding:6px 13px;cursor:pointer}
button[aria-pressed="true"]{background:#92e2cd;border-color:#92e2cd;color:#09252a}img{width:100%;height:auto;max-height:560px;object-fit:contain;background:#0b1321;margin:16px 0 8px;border-radius:10px}
#route{color:#96e4ce}code{word-break:break-all;font-size:13px}footer{font-size:14px}summary{cursor:pointer}
</style>
<main><header><b>ORANGE STREAMING</b><span id="version"></span></header>
<h1>场景包往返核对</h1><div id="route"></div>
<p>选择角色和画幅，再切换三个阶段。编辑时更改了中文字幕、横屏角色位置和竖屏摄像头裁剪。回读后的场景包摘要与编辑后相同。</p>
<article><section><nav id="actors"></nav><nav id="canvas"></nav></section>
<img id="shot" alt="场景合成预览"><section><nav id="steps"></nav><small id="info"></small></section>
<p id="details"></p><details><summary>查看本阶段场景包 SHA-256</summary><code id="digest"></code></details></article>
<footer>深灰色区域为未绑定的摄像头。未采集真实设备，未解码隐藏的视频。传输包只引用小橘，其他三款角色在预览副本中替换。记录来自测试进程，未覆盖人工操作、双系统真机验收或实际开播。Seed-san · VirtualCast, Inc.</footer>
</main><script id="payload" type="application/json">${payload}</script>
<script>
const el = id => document.getElementById(id);
const {labels,reports}=JSON.parse(el("payload").textContent);
const state = [0,0,2], groups = [];
const names = ["发送前","编辑后","回读后"];
el("route").textContent=reports.map((r,i)=> names[i]+" · "+r.os+" "+r.arch).join("   →   ");
el("version").textContent=reports[2].version+" · 9 个图层";
function paint(){
    const [actor,canvas,stage]=state, r=reports[stage],l=r.scene.layers;
    groups.forEach((list,k)=>list.forEach((b,j)=>b.setAttribute("aria-pressed",state[k]===j)));
    el("shot").src=r.images[actor][canvas];
    el("info").textContent=labels[actor]+" · "+(canvas?"720 × 1280":"1280 × 720");
    const crop=l[7].portrait.crop;
    const position=canvas?"摄像头裁剪  "+[crop.x,crop.y,crop.w,crop.h].join(" / "):"形象横向位置  "+l[8].landscape.bounds.x+"‰";
    el("details").textContent="字幕「"+l[6].input.text+"」  ·  "+position+"  ·  摄像头延迟 120 ms";
    el("digest").textContent=r.sha256;
}
[labels,["横屏","竖屏"],names].forEach((list,i)=>{
    groups.push(list.map((text,j)=>{
        const b=document.createElement("button");b.textContent=text;
        b.onclick=()=>{state[i]=j;paint()};
        el(["actors","canvas","steps"][i]).append(b);return b;
    }));
});
paint();
</script></html>`;
writeFileSync(join(root,"exchange.html"),html);
console.log("Verified 3 bundles, 24 PNG previews and round-trip changes");
