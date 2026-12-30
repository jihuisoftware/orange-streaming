// Independent packet and signal checks for the packaged dual-output trial.
// Pass the desktop executable and an unused directory. No account or devices.
import assert from "node:assert/strict";
import { execFileSync, spawnSync } from "node:child_process";
import { existsSync, mkdirSync, readFileSync, readdirSync, statSync, writeFileSync } from "node:fs";
import { join, resolve } from "node:path";

const [exe, folder] = process.argv.slice(2);
assert.ok(exe && folder, "Expected the desktop executable and an unused directory");
const root = resolve(folder);
mkdirSync(root);
const home = join(root, "临时 用户");
const profile = join(home, "Orange Streaming");
const sentinel = join(profile, "marker");
mkdirSync(profile, { recursive: true });
writeFileSync(sentinel, "preserve", { flag: "wx" });
const env = { ...process.env, LOCALAPPDATA: home, HOME: home };
for (const k of Object.keys(env)) if (k.startsWith("ORANGE_")) delete env[k];
const version = readFileSync("Cargo.toml", "utf8").match(/^version = "([0-9.]+)"/m)[1];
const ff = (tool, args) => execFileSync(join(process.env.FFMPEG_BIN ?? "",
    tool + (process.platform === "win32" ? ".exe" : "")), args,
    { windowsHide: true, timeout: 60000, maxBuffer: 16000000 });
function check(args, expected = 0) {
    const result = spawnSync(resolve(exe), ["--check-programme", ...args], {
        env, windowsHide: true, timeout: 120000,
    });
    assert.ifError(result.error);
    assert.equal(result.status, expected, "Unexpected trial exit");
    assert.deepEqual(readdirSync(profile), ["marker"]);
    assert.equal(readFileSync(sentinel, "utf8"), "preserve");
    assert.ok(!readdirSync(root).some(n => n.startsWith("orange-trial-")));
}
function inspect(file, portrait, fps, height, report, seconds) {
    const data = JSON.parse(ff("ffprobe", ["-v","error","-show_entries",
        "stream=codec_name,width,height,channels,sample_rate:packet=codec_type,pts_time,flags",
        "-of","json",file]));
    const video = data.streams.find(v => v.codec_name === "h264");
    const audio = data.streams.find(a => a.codec_name === "aac");
    const dims = [height * 16 / 9, height];
    assert.deepEqual([video.width, video.height], portrait ? dims.reverse() : dims);
    assert.deepEqual([audio.channels, +audio.sample_rate], [1, 48000]);
    const pts = type => data.packets.filter(p => p.codec_type === type).map(p => +p.pts_time);
    const times = pts("video"), sound = pts("audio");
    assert.ok(data.packets.find(p => p.codec_type === "video").flags.includes("K"));
    assert.ok(times.length >= fps * (seconds - 1) && times.length <= fps * (seconds + 1));
    assert.ok(sound.length >= Math.floor(410 * (seconds - 1) / 9));
    if (report.frames != null) {
        assert.equal(times.length, report.frames);
        assert.equal(sound.length, report.audio_packets);
        assert.equal(report.decoded_portrait, portrait);
    }
    assert.equal(statSync(file).size, report.recording_bytes);
    const decode = args => ff("ffmpeg", ["-nostdin","-v","error","-xerror","-i",file,...args,"-"]);
    const frames = decode(["-an","-vf","scale=64:36","-pix_fmt","gray","-fps_mode","passthrough","-f","rawvideo"]);
    const pcm = decode(["-vn","-f","s16le"]);
    assert.equal(frames.length, times.length * 64 * 36);
    assert.ok(Math.abs(times.length / fps - pcm.length / 96000) < 0.2);
    const flashes = [], tones = [];
    let bright = false, loud = false;
    for (const [i, t] of times.entries()) {
        assert.ok(Math.abs(t - times[0] - i / fps) < 0.002, "video discontinuity");
        const lit = frames[64 * 36 * i + 64 * 34 + 32] > 160;
        if (lit && !bright) flashes.push(t);
        bright = lit;
    }
    for (const [i, t] of sound.entries()) {
        assert.ok(Math.abs(t - sound[0] - i * 1024 / 48000) < 0.002, "AAC discontinuity");
    }
    for (let i = 0; i + 384 <= pcm.length; i += 384) {
        let power = 0;
        for (let j = i; j < i + 384; j += 2) power += pcm.readInt16LE(j) ** 2;
        const active = power / 192 > 900 ** 2;
        if (active && !loud) tones.push(sound[0] + i / 96000);
        loud = active;
    }
    const offsets = flashes.filter(f => f >= 0.5 && f <= times.at(-1) - 0.5)
        .map(f => Math.min(...tones.map(t => Math.abs(f - t) * 1000))).sort((a,b) => a-b);
    assert.ok(offsets.length >= seconds - 2 && offsets.length <= seconds);
    const p95 = offsets[Math.ceil(offsets.length * 0.95) - 1];
    assert.ok(p95 <= 100 && Math.abs(p95 - (report.sync ?? report).abs_p95_ms) < 45);
    return { width: video.width, height: video.height, frames: times.length,
        samples: pcm.length / 2, pairs: offsets.length, abs_p95_ms: +p95.toFixed(2) };
}

const cases = [];
for (const [name, fps, height, portrait, reconnect] of [
    ["横屏",25,720,false], ["竖屏",30,1080,true],
    ["重连竖屏",25,720,false,"portrait"], ["重连横屏",30,1080,true,"landscape"],
]) {
    const base = join(root, name);
    const args = [base + ".json", "--dual-loopback", "--keep-sample"];
    if (portrait) args.push("--portrait","--30fps","--1080p");
    if (reconnect) args.push("--reconnect-" + reconnect);
    check(args);
    const raw = readFileSync(args[0], "utf8");
    const r = JSON.parse(raw);
    assert.equal(r.version, version);
    assert.equal(r.passed, true);
    assert.equal(r.source, "synthetic_bars_tone");
    assert.equal(r.canvas, portrait ? "portrait" : "landscape");
    assert.equal(r.target_count, 2);
    assert.equal(r.external_target_count, 0);
    assert.deepEqual(r.loopback.map(t => t.canvas), ["landscape","portrait"]);
    for (const secret of ["127.0.0.1", "rtmp://", "control_token", "stream_key",
        "target-1", "target-2", "session_id", "临时 用户", "orange-trial-"]) assert.ok(!raw.includes(secret));
    const seconds = reconnect ? 22 : 10;
    assert.equal(r.reconnect, reconnect);
    assert.ok(r.mean_fps >= fps * 0.95 && r.fps_samples.length >= seconds - 3 && r.sync.pairs.length >= seconds - 1);
    if (reconnect) {
        assert.equal(r.master_continuity.passed,true);
        assert.equal(r.master_continuity.recording_bytes,r.recording_bytes);
    }
    const master = inspect(base + ".mp4",portrait,fps,height,r.master_continuity ?? r,seconds);
    const receivers = r.loopback.map(t => {
        assert.ok(t.passed && t.retries === 0 && t.lagged_packets === 0);
        const file = base + "." + t.canvas;
        const tall = t.canvas === "portrait";
        if (t.canvas === reconnect) {
            assert.equal(t.connections,2);
            assert.ok(Number.isInteger(t.gap_ms) && t.gap_ms >= 0 && t.gap_ms <= 1500);
            assert.ok(t.skipped_frames >= 0 && t.skipped_frames <= fps + 2);
            assert.equal(t.segments.length,2);
            const segments = t.segments.map((s,i) => {
                assert.ok(s.passed && s.missing === 0 && s.pairs >= 9);
                return inspect(file + (i ? ".2.mp4" : ".mp4"),tall,fps,height,s,11);
            });
            return { canvas:t.canvas, gap_ms:t.gap_ms, skipped_frames:t.skipped_frames, segments };
        }
        assert.ok(t.connections === 1 && t.skipped_frames === 0 && t.segments == null);
        assert.ok(t.missing === 0 && t.pairs >= seconds - 2);
        return inspect(file + ".mp4",tall,fps,height,t,seconds);
    });
    check(args,1);
    assert.equal(readFileSync(args[0],"utf8"),raw);
    cases.push({ fps, reconnect, mean_fps: r.mean_fps, master, receivers });
}
const protectedFile = join(root,"busy.portrait.mp4");
writeFileSync(protectedFile,"existing",{flag:"wx"});
check([join(root,"busy.json"),"--dual-loopback","--keep-sample"],1);
assert.equal(readFileSync(protectedFile,"utf8"),"existing");
assert.ok(!existsSync(join(root,"busy.json")) && !existsSync(join(root,"busy.mp4")));
const retry = join(root,"busy.landscape.json");
check([retry,"--reconnect-landscape"],1);
check([retry,"--dual-loopback","--reconnect-landscape","--reconnect-portrait"],1);
assert.ok(!existsSync(retry));
const second = join(root,"occupied.portrait.2.mp4");
writeFileSync(second,"existing",{flag:"wx"});
check([join(root,"occupied.json"),"--dual-loopback","--reconnect-portrait","--keep-sample"],1);
assert.equal(readFileSync(second,"utf8"),"existing");
assert.deepEqual(readdirSync(root).filter(n=>n.startsWith("occupied.")),["occupied.portrait.2.mp4"]);
const result = { version, cases, private_profile_preserved: true, no_clobber: true };
writeFileSync(join(root,"verified.json"),JSON.stringify(result,null,2)+"\n",{flag:"wx"});
console.log("Dual trial evidence",JSON.stringify(result));
