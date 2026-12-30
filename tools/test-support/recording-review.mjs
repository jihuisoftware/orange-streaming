// Verify only the short, local test recording produced by local_recording_review.
// Do not transcode or export any recording data into the report.
import { strict as assert } from "node:assert";
import { execFileSync } from "node:child_process";
import { readdirSync, readFileSync, statSync } from "node:fs";
import { join } from "node:path";
import { verifyAudioTiming } from "./mp4-audio-timing.mjs";

const folder = process.argv[2];
const report = JSON.parse(readFileSync(join(folder, "verified.json"), "utf8"));
const files = readdirSync(folder);
const [original] = files.filter(f => f.endsWith(".flv"));
assert.equal(files.filter(f => f.endsWith(".flv")).length, 1);
const copy = original.slice(0, -4) + "-review-1.mp4";
const binary = name => join(process.env.FFMPEG_BIN ?? "", name + (process.platform === "win32" ? ".exe" : ""));
function packets(file) {
    const path = join(folder, file);
    assert.ok(statSync(path).size < 64 * 1024 * 1024);
    execFileSync(binary("ffmpeg"), ["-v", "error", "-xerror", "-i", path,
        "-map", "0:v:0", "-map", "0:a:0", "-f", "null", "-"], { windowsHide: true });
    const text = execFileSync(binary("ffprobe"), ["-v", "error", "-show_packets",
        "-show_entries", "packet=codec_type,pts_time,dts_time,data_hash", "-show_data_hash", "sha256",
        "-of", "json", path], { encoding: "utf8", windowsHide: true, maxBuffer: 8 * 1024 * 1024 });
    return JSON.parse(text).packets;
}
const audio_timing = verifyAudioTiming(join(folder, copy), report.audio_packets);
const left = packets(original);
const right = packets(copy);
assert.equal(left.length, right.length);
const tracks = {};
for (const kind of ["video", "audio"]) {
    const source = left.filter(p => p.codec_type === kind);
    const result = right.filter(p => p.codec_type === kind);
    assert.ok(source.length > 100);
    assert.equal(source.length, result.length);
    assert.equal(source.length, kind === "video" ? report.frames : report.audio_packets);
    let maxUs = 0;
    for (let i = 0; i < source.length; i++) {
        assert.match(source[i].data_hash, /^SHA256:[a-f0-9]{64}$/);
        assert.equal(source[i].data_hash, result[i].data_hash);
        for (const field of ["pts_time", "dts_time"]) {
            const us = Math.round(Math.abs(Number(source[i][field]) - Number(result[i][field])) * 1e6);
            assert.ok(us <= 2000, kind + " packet timestamp changed");
            maxUs = Math.max(maxUs, us);
        }
    }
    tracks[kind] = { matched_packets: source.length, max_delta_us: maxUs };
}
assert.ok(report.original_preserved && report.playback.released);
assert.equal(report.playback.output_gain, 0);
assert.equal(report.playback.seek_48k, 264000);
assert.ok(report.playback.decoded_peak > 100);
// Independently locate the transition and the matching tone in the copy.
const inspect=report.playback.alignment;
assert.ok(inspect.cancelled && inspect.paused && inspect.frames>=48 && inspect.bins===2000);
const summary=inspect.report;
assert.equal(summary.source,"manual_recording_marks");
assert.equal(summary.sample_rate,48000);
assert.equal(summary.marks.length,1);
const mark=summary.marks[0];
const decode=(...args)=>execFileSync(binary("ffmpeg"),["-nostdin","-v","error","-xerror","-i",join(folder,copy),...args,"-"],{windowsHide:true,maxBuffer:8*1024*1024});
const pixels=decode("-an","-vf","scale=16:16:flags=neighbor","-fps_mode","passthrough","-pix_fmt","gray","-f","rawvideo");
const video=right.filter(p=>p.codec_type==="video").map(p=>Math.round(+p.pts_time*48000)).sort((a,b)=>a-b);
assert.equal(video.length*256,pixels.length);
const edge=video.findIndex(t=>Math.abs(t-mark.video_sample)<=48);
assert.ok(edge>0 && pixels[256*(edge-1)+248]<180 && pixels[256*edge+248]>=180);
// Verify the two exported PNGs against adjacent decoded presentation
// frames. Checking dimensions alone would allow an upscaled thumbnail.
const size = JSON.parse(execFileSync(binary("ffprobe"), ["-v","error","-select_streams","v:0",
    "-show_entries","stream=width,height","-of","json",join(folder,copy)],{windowsHide:true,encoding:"utf8"})).streams[0];
assert.equal(inspect.stills.length,2);
const raw = decode("-an","-vf","scale=160:90:flags=area","-fps_mode","passthrough","-pix_fmt","gray","-f","rawvideo");
const area = 160 * 90;
assert.equal(raw.length,area * video.length);
// Full-frame RGB check at the native size. Orange makes local NV12
// with the limited-range BT.601 matrix. Uneven padding and chroma-plane
// shifts are visible here even when the flash survives a reduced preview.
const rgb = decode("-an","-vf","select=between(n\\,"+(edge-1)+"\\,"+edge+"),scale=in_color_matrix=bt601",
    "-fps_mode","passthrough","-pix_fmt","rgb24","-f","rawvideo");
const stride = size.width*size.height*3;
assert.equal(rgb.length,2*stride);
function rgbError(name,i) {
    const decoded = execFileSync(binary("ffmpeg"),["-nostdin","-v","error","-xerror","-i",join(folder,name),
        "-pix_fmt","rgb24","-f","rawvideo","-"],{windowsHide:true,maxBuffer:8*1024*1024});
    assert.equal(decoded.length,stride);
    const offset=i*stride;
    let sum=0;
    for (let j=0;j<stride;j++) sum+=Math.abs(rgb[offset+j]-decoded[j]);
    return sum/stride;
}
const stills = ["before.png","flash.png"].map((name,i) => {
    const record = inspect.stills[i];
    const file = join(folder,name);
    const frame = edge - 1 + i;
    assert.ok(record.pixel_round_trip && Math.abs(record.at_48k-video[frame])<=48);
    assert.equal(record.bytes,statSync(file).size);
    assert.ok(record.bytes>24 && record.bytes<=16*1024*1024);
    const bytes = readFileSync(file);
    assert.equal(bytes.subarray(0,8).toString("hex"),"89504e470d0a1a0a");
    assert.deepEqual([bytes.readUInt32BE(16),bytes.readUInt32BE(20)],[size.width,size.height]);
    assert.deepEqual([record.width,record.height],[size.width,size.height]);
    const decoded = execFileSync(binary("ffmpeg"),["-nostdin","-v","error","-xerror","-i",file,
        "-vf","scale=160:90:flags=area","-pix_fmt","gray","-f","rawvideo","-"],{windowsHide:true});
    assert.equal(decoded.length, area);
    const diff = n => decoded.reduce((sum,y,p) => sum+Math.abs(y-raw[n*area+p]),0)/area;
    const error = diff(frame);
    const neighbor = diff(i ? frame-1 : frame+1);
    assert.ok(error<12 && error<neighbor, "PNG does not match the selected frame");
    const flash = decoded[84*160+80];
    assert.equal(flash>=180,i===1);
    const mean_rgb_error = rgbError(name,i);
    assert.ok(mean_rgb_error<(report.os==="windows"?3:12), "RGB pixels differ from the reference");
    return {frame,mean_rgb_error,mean_luma_error:error,neighbor_error:neighbor,flash_luma:flash};
});
const system_color_error = report.os==="windows" ? rgbError("system.png",1) : undefined;
const pcm=decode("-vn","-ar","48000","-ac","1","-f","s16le");
const audioOrigin=Math.round(48000*Number(right.find(p=>p.codec_type==="audio").pts_time));
let onset=video[edge]-24000;
while (onset<video[edge]+24000 && Math.abs(pcm.readInt16LE(2*(onset-audioOrigin)))<=900) onset++;
assert.ok(onset<video[edge]+24000);
assert.ok(Math.abs(mark.audio_sample-onset)<=4*48);
assert.equal(mark.offset_ms,(mark.audio_sample-mark.video_sample)/48);
assert.equal(summary.abs_p95_ms,Math.abs(mark.offset_ms));
console.log(JSON.stringify({ ...report, decoded_both: true, stills, system_color_error, tracks, audio_timing, independent_mark:{video_sample:video[edge],audio_sample:onset,offset_ms:(onset-video[edge])/48} }));
