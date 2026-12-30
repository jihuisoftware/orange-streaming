// Only synthetic fixtures produced by the two Rust tests below may cross jobs.
// A Windows-only rehearsal must be explicitly requested and cannot pass as Mac.
import assert from "node:assert/strict";
import { createHash } from "node:crypto";
import { execFileSync } from "node:child_process";
import { mkdirSync, readFileSync, readdirSync, writeFileSync } from "node:fs";
import { arch, platform } from "node:process";
import { join, resolve } from "node:path";

const [stage, cpu, location] = process.argv.slice(2);
assert.ok(["send", "edit", "verify"].includes(stage));
assert.ok(["windows", "aarch64", "x86_64", "rehearsal"].includes(cpu));
assert.equal(stage === "send", cpu === "windows");
assert.ok(location, "provide a fresh handoff directory");
const root = resolve(location);
const version = readFileSync("Cargo.toml", "utf8").match(/^version = "([0-9.]+)"/m)[1];
const commit = execFileSync("git", ["rev-parse", "HEAD"], { encoding: "utf8" }).trim();
assert.match(commit, /^[0-9a-f]{40}$/);
if (process.env.GITHUB_ACTIONS === "true") {
    assert.equal(commit, process.env.GITHUB_SHA);
    assert.notEqual(cpu, "rehearsal", "hosted checks require a native Mac edit");
}
const expected = step => step === "edit" && cpu !== "rehearsal"
    ? ["macos", cpu] : ["windows", "x86_64"];
const host = [{ win32: "windows", darwin: "macos" }[platform], { x64: "x86_64", arm64: "aarch64" }[arch]];
assert.deepEqual(host, expected(stage), "wrong operating system or CPU");
const digest = path => createHash("sha256").update(readFileSync(path)).digest("hex");
const sceneFiles = ["studio.orange-scene", "result.json", ...["", "copper-fox-", "studio-fox-", "seed-san-"]
    .flatMap(prefix => ["wide", "tall"].map(canvas => prefix + canvas + ".png"))];
const roomFiles = ["room.orange-room", "playlist.orange-room", "room.json"];
const receipt = step => join(root, step + ".json");
const files = step => {
    const hashes = {};
    for (const [group, allow] of [["scene", sceneFiles], ["room", step === "verify" ? ["room.json"] : roomFiles]]) {
        const dir = join(root, group, step);
        const entries = readdirSync(dir, {withFileTypes:true});
        assert.ok(entries.every(f => f.isFile()));
        assert.deepEqual(entries.map(f => f.name).sort(), [...allow].sort());
        for (const name of allow) hashes[group + "/" + name] = digest(join(dir, name));
    }
    return hashes;
};

function check(step) {
    const manifest = JSON.parse(readFileSync(receipt(step), "utf8"));
    const [os, architecture] = expected(step);
    assert.deepEqual(manifest, {commit, version, stage:step, os, arch:architecture, files:files(step)});
    const scene = JSON.parse(readFileSync(join(root, "scene", step, "result.json"), "utf8"));
    const room = JSON.parse(readFileSync(join(root, "room", step, "room.json"), "utf8"));
    for (const report of [scene, room]) {
        assert.equal(report.version, version);
        assert.deepEqual([report.os, report.arch], [os, architecture]);
    }
    assert.equal(scene.stage, step);
    assert.equal(scene.sha256, manifest.files["scene/studio.orange-scene"]);
    assert.equal(scene.camera_bound, false);
    assert.equal(scene.camera_is_placeholder, true);
    assert.equal(scene.hidden_video_decoded, false);
    assert.equal(room.scenes, 4);
    assert.equal(room.output_started, false);
    assert.equal(room.rebind_voices, 1);
    assert.equal(room.rebind_captures, 2);
    assert.deepEqual(scene.scene.layers[7].capture_size,[1280,720]);
    assert.equal(room.seen_edits, step === "verify");
    const sender = {send:"send", edit:"send", verify:"edit"}[step];
    assert.equal(room.sha256, digest(join(root, "room", sender, "room.orange-room")));
    assert.equal(room.playlist.sha256, digest(join(root, "room", sender, "playlist.orange-room")));
    assert.equal(room.playlist.rounds, step === "verify" ? 3 : 2);
    assert.equal(room.playlist.entries, 4);
    assert.equal(room.playlist.bindings, 0);
    assert.equal(room.playlist.output_started, false);
    assert.equal(room.playlist.room_reopened, true);
    return manifest;
}

const prior = {edit:"send", verify:"edit"}[stage];
if (prior) check("send");
if (stage === "verify") check("edit");
const env = {...process.env};
for (const key of Object.keys(env)) if (key.startsWith("ORANGE_")) delete env[key];
// Share Cargo's native target directory with packaging/macos/build.sh.
const target = platform === "darwin" ? host[1] + "-apple-darwin" : "";
const targetArgs = target ? ["--target", target] : [];
function run(test, params) {
    const args = ["test", "--workspace", "--locked", ...targetArgs, "--bin", "orange-streaming", test, "--", "--ignored", "--exact", "--nocapture"];
    const output = execFileSync("cargo", args, {
        env: {...env, ...params}, stdio:["ignore", "pipe", "inherit"], encoding:"utf8", windowsHide:true
    });
    assert.ok(output.includes(test) && output.includes("1 passed; 0 failed"), "expected exactly one test: " + test);
}
for (const group of ["room", "scene"]) mkdirSync(join(root,group), {recursive:true});
const bin = resolve(env.CARGO_TARGET_DIR ?? "target", target, "debug", "orange-avatar-worker" + (platform === "win32" ? ".exe" : ""));
execFileSync("cargo", ["build","--locked",...targetArgs,"-p","orange-avatar-worker"], {env, stdio:"inherit", windowsHide:true});
run("scene_studio::tests::native_scene_exchange", {
    ORANGE_EXCHANGE_STAGE:stage, ORANGE_EXCHANGE_OUT:join(root,"scene",stage), ORANGE_EXCHANGE_WORKER:bin,
    ...(prior && {ORANGE_EXCHANGE_IN:join(root,"scene",prior,"studio.orange-scene")})
});
run("scene_studio::transfer::tests::native_room_handoff", {
    ORANGE_ROOM_STAGE:stage, ORANGE_ROOM_OUT:join(root,"room",stage), ORANGE_ROOM_WITH_PLAYLIST:"1",
    ...(prior && {ORANGE_ROOM_IN:join(root,"room",prior,"room.orange-room")})
});
writeFileSync(receipt(stage), JSON.stringify({commit,version,stage,os:host[0],arch:host[1],files:files(stage)}), {flag:"wx"});
const summary = check(stage);
if (stage === "verify") {
    execFileSync(process.execPath, ["tools/test-support/scene-exchange-report.mjs",join(root,"scene")], {stdio:"inherit"});
    const room = JSON.parse(execFileSync(process.execPath, ["tools/test-support/room-handoff-report.mjs",join(root,"room")], {encoding:"utf8"}));
    assert.equal(room.mac_native_edit, cpu !== "rehearsal");
    assert.deepEqual(room.playlist.rounds, [2,3]);
    const route = room.stages.map(s => s.os + "/" + s.arch).join(" -> ");
    console.log(JSON.stringify({route, commit, version, scene:summary.files["scene/studio.orange-scene"],room}));
    if (env.GITHUB_STEP_SUMMARY) writeFileSync(env.GITHUB_STEP_SUMMARY,
        "### Native handoff · " + version + "\n\n" + route + "\n\n" +
        "Validated 24 previews, Chinese text, both layouts and a four-scene room with its actor, with and without a playlist. Device bindings stayed local.\n\n" +
        "Returned scene SHA-256 `" + summary.files["scene/studio.orange-scene"] + "`\n\n" +
        "Returned room SHA-256 `" + room.sha256[1] + "`\n\n" +
        "Returned room with playlist SHA-256 `" + room.playlist.sha256[1] + "`\n", {flag:"a"});
}
console.log([stage,...host,version,commit].join(" "));
