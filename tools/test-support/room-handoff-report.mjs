// Parse only the bounded synthetic handoff fixture. Never supply a user room.
import assert from "node:assert/strict";
import { execFileSync } from "node:child_process";
import { createHash } from "node:crypto";
import { readFileSync, readdirSync, statSync } from "node:fs";
import { join } from "node:path";

const [root, playback] = process.argv.slice(2);
assert.ok(root, "Specify the directory with send, edit and verify results");
const hash = bytes => createHash("sha256").update(bytes).digest("hex");
const report = phase => JSON.parse(readFileSync(join(root,phase,"room.json"),"utf8"));
const send = report("send"), edit = report("edit"), verify = report("verify");
assert.equal(send.os,"windows");
assert.equal(verify.os,"windows");
assert.ok(["macos","windows"].includes(edit.os));
assert.equal(send.sha256,edit.sha256);
assert.notEqual(edit.sha256,verify.sha256);
assert.ok(!send.seen_edits && !edit.seen_edits && verify.seen_edits);
for (const row of [send,edit,verify]) {
    assert.equal(row.actor_digest,send.actor_digest);
    assert.equal(row.version,send.version);
    assert.equal(row.output_started,false);
    assert.equal(row.rebind_voices,1);
    assert.equal(row.scenes,4);
}
const withPlaylist = Boolean(send.playlist);
for (const row of [send,edit,verify]) {
    assert.equal(Boolean(row.playlist), withPlaylist);
}
function check(phase,received,playlist=false) {
    const path = join(root,phase,playlist ? "playlist.orange-room" : "room.orange-room");
    assert.ok(statSync(path).size < 16 * 1024 * 1024);
    const bytes = readFileSync(path);
    assert.equal(hash(bytes),received.sha256);
    assert.equal(bytes.length,received.bytes);
    let pos = 0;
    const take = n => {
        assert.ok(n > 0 && n <= bytes.length - pos);
        const value = bytes.subarray(pos,pos+n);
        pos += n;
        return value;
    };
    const field = () => take(take(4).readUInt32LE());
    assert.equal(take(8).toString(),playlist ? "ORROOM02" : "ORROOM01");
    const data = field();
    assert.equal(hash(data),take(32).toString("hex"));
    const manifest = JSON.parse(data.toString("utf8"));
    assert.deepEqual(manifest.video,{resolution:"p1080",rate:"fps30",bitrate_kbps:5400,encoder:null});
    assert.deepEqual(manifest.actors,[send.actor_digest]);
    assert.equal(Object.hasOwn(manifest, "playlist"), playlist);
    assert.equal(manifest.presenter.confirm_voice.length,1);
    for (const profile of Object.values(manifest.presenter.sheet.presenters)) {
        assert.equal(profile.voice.id,"");
    }
    const images = new Set(), clips = new Set();
    let slots = 0;
    for (const {layers} of manifest.deck.scenes) {
        for (const layer of layers) {
            const {input} = layer;
            if (input.kind === "image") images.add(input.digest);
            if (input.kind === "media") clips.add(input.clip.file.digest);
            if (input.kind === "capture") {
                slots++;
                assert.ok(!("target" in input));
                assert.equal(input.source,"camera");
                assert.equal(input.standby_on_loss,true);
                assert.deepEqual(layer.capture_size,[1280,720]);
                assert.deepEqual(layer.masks,[{x:50,y:20,w:250,h:120}]);
                assert.equal(layer.video_delay_ms,120);
            }
        }
    }
    assert.equal(slots,2);
    assert.equal(images.size,2);
    assert.equal(clips.size,1);
    for (const digest of [...manifest.actors,...Array.from(images).sort(),...clips]) {
        assert.equal(hash(field()),digest);
    }
    assert.equal(pos,bytes.length);
    return manifest;
}
const original = check("send",send);
const edited = check("edit",verify);
let playlist;
if (withPlaylist) {
    const sent = check("send",send.playlist,true);
    const returned = check("edit",verify.playlist,true);
    const ids = [[1,2,1,4],[2,4,2,1]];
    assert.equal(send.playlist.sha256,edit.playlist.sha256);
    assert.notEqual(edit.playlist.sha256,verify.playlist.sha256);
    for(const row of [send,edit,verify]) {
        assert.equal(row.playlist.output_started,false);
        assert.equal(row.playlist.room_reopened,true);
        assert.equal(row.playlist.bindings,0);
        assert.equal(row.playlist.entries,4);
        assert.equal(row.playlist.rounds,row === verify ? 3 : 2);
    }
    for(const [idx,manifest] of [sent,returned].entries()) {
        const {playlist:order, ...rest} = manifest;
        assert.deepEqual(rest,idx ? edited : original);
        // The fixture uses only integer fields. Check each fingerprint
        // independently against the portable scene, including repeated IDs.
        const items = ids[idx].map((id,i) => {
            const scene = manifest.deck.scenes.find(s => s.id===id);
            assert.ok(scene);
            const transition = i===1 ? {effect:"dissolve",duration_ms:400} : {effect:"cut",duration_ms:0};
            return {entry:{id,hold:{kind:"seconds",seconds:i+1},transition},
                scene_sha256:hash(Buffer.from(JSON.stringify(scene),"utf8"))};
        });
        assert.deepEqual(order,{version:1,rounds:idx+2,items});
    }
    playlist={entries:4,rounds:[2,3],scene_ids:ids,
        sha256:[send.playlist.sha256,verify.playlist.sha256],
        sizes:[send.playlist.bytes,verify.playlist.bytes],bindings:0,output_started:false};
}
const selected = original.deck.scenes.find(scene => scene.id===original.deck.selected);
selected.layers[6].input.text = "你好，欢迎回到直播间";
selected.layers[7].portrait.crop = {x:80,y:50,w:810,h:900};
selected.layers[8].landscape.bounds.x = 540;
original.presenter.opening = "移交后试播";
assert.deepEqual(original,edited);
const result = {
    version:send.version, stages:[send,edit,verify].map(({os,arch}) => ({os,arch})),
    mac_native_edit:edit.os==="macos",sha256:[send.sha256,verify.sha256],playlist,
    capture_slots:2, capture_size:[1280,720], masks_per_camera:1, device_bindings:0,
    sizes:[send.bytes,verify.bytes], scenes:4, distinct_images:2, distinct_media:1, bundled_actors:1,
    changed:["opening","text","portrait_camera_crop","landscape_avatar_x"],
};
if (playback) {
    const folder = join(playback,"transferred");
    const files = readdirSync(folder).filter(name=>/^Orange-\d+-\d+-\d+-\d+\.mp4$/.test(name));
    assert.equal(files.length,1);
    const movie = join(folder,files[0]);
    const run = (name,args) => execFileSync(join(process.env.FFMPEG_BIN ?? "",name+(process.platform==="win32"?".exe":"")),args,{maxBuffer:16*1024*1024});
    const {streams} = JSON.parse(run("ffprobe",["-v","error","-show_streams","-of","json",movie]));
    const video = streams.find(s=>s.codec_name==="h264");
    assert.deepEqual([video.width,video.height,video.r_frame_rate],[1920,1080,"30/1"]);
    assert.ok(streams.some(s=>s.codec_name==="aac" && s.sample_rate==="48000"));
    const decode = args => run("ffmpeg",["-v","error","-xerror","-nostdin","-i",movie,...args,"-"]);
    const frames = decode(["-an","-vf","scale=32:18","-fps_mode","passthrough","-pix_fmt","gray","-f","rawvideo"]);
    const pcm = decode(["-vn","-ac","1","-ar","48000","-f","s16le"]);
    const area = 32*18;
    assert.ok(frames.length%area===0 && frames.length/area>=60);
    const first = frames.subarray(0,area);
    let change = 0;
    first.forEach((v,i)=>{change+=Math.abs(v-frames[frames.length-area+i]);});
    assert.ok(change/area>10);
    let peak=0, pre=0;
    for(let i=0;i<pcm.length;i+=2){
        const value=Math.abs(pcm.readInt16LE(i));
        if(i<48000) pre=Math.max(pre,value);
        peak=Math.max(peak,value);
    }
    assert.ok(pre<=2 && peak>650);
    result.recording={format:"1080p30 H.264/AAC",frames:frames.length/area,samples_48k:pcm.length/2,initial_peak:pre,peak};
}
console.log(JSON.stringify(result,null,2));
