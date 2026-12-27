// Run the actual team server and desktop tests in a disposable PostgreSQL
// cluster. Use Cargo's artifact reports to avoid picking up a stale test exe.
import assert from "node:assert/strict";
import { execFileSync } from "node:child_process";
import { existsSync, writeFileSync } from "node:fs";
import { join, resolve } from "node:path";

const [output, target] = process.argv.slice(2);
assert.ok(output && !existsSync(output), "Specify a new JSON evidence path");
const pg = resolve(process.env.ORANGE_TEST_PG_BIN ?? "target/postgres-tests/pgsql/bin");
const suffix = process.platform === "win32" ? ".exe" : "";
for (const name of ["initdb","pg_ctl","psql","pg_dump","pg_restore"]) {
    assert.ok(existsSync(join(pg, name + suffix)), "Missing PostgreSQL tool " + name);
}
function build(args) {
    const flags = ["--locked", "--message-format=json"];
    if (target) flags.push("--target", target);
    const lines = execFileSync("cargo", [...args,...flags], { encoding:"utf8", maxBuffer:32*1024*1024 });
    const binaries = new Map();
    for (const line of lines.trim().split(/\r?\n/)) {
        const item = JSON.parse(line);
        if (item.reason === "compiler-artifact" && item.executable) {
            binaries.set(item.target.name, item.executable);
        }
    }
    return name => {
        assert.ok(binaries.has(name), "Missing Cargo executable " + name);
        return binaries.get(name);
    };
}
const server = process.env.ORANGE_TEST_TEAM_SERVER
    ? resolve(process.env.ORANGE_TEST_TEAM_SERVER)
    : build(["build","--release","-p","orange-team-server","-p","orange-avatar-worker","-p","orange-media-worker","-p","orange-streaming"])("orange-team-server");
assert.ok(existsSync(server), "Missing team server executable");
const test = build(["test","--workspace","--no-run","--bin","orange-streaming","--test","tenancy"]);
const env = { ...process.env };
for (const key of Object.keys(env)) {
    if (key.startsWith("ORANGE_") || key === "FFMPEG_BIN") delete env[key];
}
env.ORANGE_TEST_PG_BIN = pg;
env.ORANGE_TEST_DESKTOP_PANEL = test("orange-streaming");
env.ORANGE_TEST_TEAM_SERVER = server;
env.NO_PROXY = "localhost,127.0.0.1";
const log = execFileSync(test("tenancy"), ["postgres_membership_revocation_and_draft_isolation",
    "--ignored","--exact","--nocapture","--test-threads=1"], { env, encoding:"utf8", maxBuffer:4*1024*1024 });
const match = log.match(/TEAM_STUDIO_CHECK (\{[^\r\n]*\})/);
assert.ok(match, "The desktop test did not report a rehearsal");
const report = JSON.parse(match[1]);
function measurement(tag) {
    const row = log.split(/\r?\n/).find(line => line.includes(tag + " "));
    assert.ok(row, "Missing " + tag);
    return JSON.parse(row.slice(row.indexOf(tag) + tag.length + 1));
}
report.transfer = measurement("SCENE_TRANSFER_CHECK");
report.resume_access = measurement("SCENE_RESUME_AUTH");
report.scene_desktop = measurement("SCENE_RESUME_DESKTOP");
for (const field of ["upload_paused_at", "download_paused_at"]) {
    assert.ok(report.scene_desktop[field] >= 1048576 && report.scene_desktop[field] < report.scene_desktop.bytes);
}
assert.equal(report.scene_desktop.upload_restarts + report.scene_desktop.download_restarts, 0);
assert.equal(report.scene_desktop.same_digest, true);
assert.equal(report.transfer.resumed_at, 1048576);
assert.ok(report.transfer.bytes > report.transfer.resumed_at);
assert.equal(report.transfer.cross_boundary, 35);
assert.equal(report.transfer.suffix, 9);
for (const field of ["same_receipt", "corrupt_rejected", "discarded", "unpublished_until_commit",
    "other_team_denied", "viewer_upload_denied", "etag_fallback"]) {
    assert.equal(report.transfer[field], true, field);
}
for (const field of ["different_member_denied", "demoted_finish_denied",
    "revoked_resume_denied", "restored_range"]) {
    assert.equal(report.resume_access[field], true, field);
}
assert.equal(report.os, process.platform === "darwin" ? "macos" : "windows");
assert.deepEqual(report.original,report.restored);
assert.equal(report.original.started,false);
assert.equal(report.original.rooms,2);
assert.equal(report.original.primary_layers,7);
assert.equal(report.original.primary_media,1);
assert.equal(report.original.standby_layers,12);
assert.equal(report.original.animated_standby_layers,11);
assert.match(report.original.actor,/^[a-f0-9]{64}$/);
assert.ok(report.cancelled_before_creation && report.wrong_size_rejected && report.credentials_absent);
writeFileSync(output, JSON.stringify(report,null,2)+"\n", {flag:"wx"});
console.log("Team rehearsal and profile restore passed on", report.os,report.arch,report.version);
