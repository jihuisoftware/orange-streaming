// Cross-check the installed indexes independently of the Rust generator.
// Only reads local build inputs and package files. No executable is launched
// from the inspected directory.
import assert from "node:assert/strict";
import { execFileSync } from "node:child_process";
import { createHash } from "node:crypto";
import { readFileSync } from "node:fs";
import { join, resolve } from "node:path";
import { fileURLToPath } from "node:url";

const sha = data => createHash("sha256").update(data).digest("hex");
const win = "x86_64-pc-windows-msvc";
const targets = { windows: win, node: win, "aarch64-apple-darwin": "aarch64-apple-darwin", "x86_64-apple-darwin": "x86_64-apple-darwin" };
const read = file => readFileSync(file, "utf8");

export function verify(folder, profile) {
    assert.ok(Object.hasOwn(targets, profile));
    const text = read(join(folder, "THIRD-PARTY-NOTICES.txt"));
    const data = read(join(folder, "components.json"));
    const index = JSON.parse(data);
    const version = read("Cargo.toml").match(/^version = "([0-9.]+)"/m)[1];
    assert.equal(index.format, "orange-components/1");
    assert.equal(index.profile, profile);
    assert.equal(index.target, targets[profile]);
    assert.equal(index.release, version);
    assert.equal(sha(text), index.notices_sha256);
    const programs = ["orange-avatar-worker","orange-media-worker"];
    if (profile !== "node") programs.unshift("orange-streaming");
    if (targets[profile] === win) programs.push("orange-team-server");
    if (profile === "windows") programs.push("orange-installer-guard");
    assert.deepEqual(index.binaries, programs);
    const entries = new Set();
    const chunks = text.split(/\n=== SHA-256 ([a-f0-9]{64}) ===\n/);
    for (let i = 1; i < chunks.length; i += 2) {
        assert.equal(chunks[i], sha(chunks[i+1].slice(0,-1)));
        assert.ok(!entries.has(chunks[i]));
        entries.add(chunks[i]);
    }
    for (const value of [process.cwd(), process.env.USERPROFILE, process.env.HOME]) {
        if (!value || value.length < 4) continue;
        for (const needle of [value, value.replaceAll("\\","/"), JSON.stringify(value).slice(1,-1)]) {
            assert.ok(!data.includes(needle) && !text.includes(needle), "unexpected local path");
        }
    }

    const lock = new Map();
    for (const record of read("Cargo.lock").split("[[package]]").slice(1)) {
        const header = record.split("dependencies = [")[0];
        const field = name => header.match(new RegExp("^"+name+' = "([^"]+)"',"m"))?.[1];
        if (!field("source")) continue;
        lock.set(field("name")+" v"+field("version"),field("checksum"));
    }
    const args = ["tree","--offline","--locked","--target",index.target,"--prefix","none","-e","normal,build","--color","never",...programs.flatMap(p=>["-p",p])];
    const lines = execFileSync("cargo", args, {encoding:"utf8", windowsHide:true}).split(/\r?\n/);
    const expected = new Set(lines.filter(Boolean).map(l=>l.split(" ").slice(0,2).join(" ")).filter(key=>lock.has(key)));
    const links = new Set();
    const installed = new Set();
    for (const c of index.components) {
        const key = c.name+" v"+c.version;
        assert.ok(!installed.has(key));
        installed.add(key);
        assert.ok(c.license && Object.keys(c.notices).length, key);
        assert.equal(c.crate_sha256, lock.get(key), key);
        assert.ok(text.includes("\n"+c.name+" "+c.version+"  ["+c.license+"]"), key);
        for (const id of Object.values(c.notices)) {
            assert.ok(entries.has(id),key);
            links.add(id);
        }
    }
    assert.deepEqual(installed,expected);
    assert.deepEqual(entries,links);
    assert.deepEqual(index.characters.map(c=>c.id).sort(),["copper-fox","orange-duck","seed-san","studio-fox"]);
    for (const c of index.characters) {
        const original = JSON.parse(read(join("assets","characters",c.id,"character.json")));
        assert.equal(original.attribution,c.attribution);
        assert.ok(text.includes(c.attribution));
        assert.match(c.pack_sha256,/^[a-f0-9]{64}$/);
    }
    const fonts = index.components.find(c=>c.name==="epaint_default_fonts");
    const sqlite = index.components.find(c=>c.name==="libsqlite3-sys");
    if (profile === "node") assert.ok(!fonts);
    else {
        assert.equal(fonts.fonts.length,4);
        for (const name of ["Hack-Regular.txt","OFL.txt","UFL.txt","emoji-icon-font-mit-license.txt"]) {
            assert.ok(fonts.notices["fonts/"+name]);
        }
    }
    assert.equal(Boolean(sqlite.bundled_sqlite), targets[profile]===win);
    return {profile,version,components:installed.size,texts:entries.size,characters:index.characters.length,
        fonts:fonts?.fonts.length??0,bundled_sqlite:sqlite.bundled_sqlite??null,
        review:index.components.filter(c=>c.review.length).map(c=>c.name+" "+c.version),
        component_hash:sha(data),notice_hash:sha(text)};
}

if (resolve(process.argv[1])===fileURLToPath(import.meta.url)) {
    console.log(JSON.stringify(verify(process.argv[2],process.argv[3])));
}
