// Check an actual packaged desktop in a new location. Keep native errors,
// local paths and arbitrary report content out of workflow annotations.
import { spawnSync } from "node:child_process";
import { existsSync, readFileSync, realpathSync, statSync } from "node:fs";
import { resolve } from "node:path";
import { fileURLToPath } from "node:url";

const formats = ["mp4", "mp3", "m4a", "wav"];
const issues = new Set(["storage","import","prepare","timeout","decode","picture","audio","restart","release","cancelled"]);
export function verifyMedia(data, version, os, arch) {
    if (!version || !os || !arch || data?.version !== version || data.os !== os || data.arch !== arch ||
        data.source !== "synthetic_media" || data.rate !== 48000 || !Array.isArray(data.checks)) {
        return "missing or incompatible media report";
    }
    if (data.issue !== null) return issues.has(data.issue) ? "check failed at " + data.issue : "invalid result";
    if (data.checks.length !== formats.length) return "incomplete media report";
    for (const [index,format] of formats.entries()) {
        const row = data.checks[index];
        if (row?.format !== format) return "unexpected sample order";
        if (row.issue !== null) return format + " failed at " + (issues.has(row.issue) ? row.issue : "unknown stage");
        if (!Number.isSafeInteger(row.elapsed_ms) || row.elapsed_ms < 0 || row.samples !== 67200 ||
            row.restarted !== true || !Number.isSafeInteger(row.peak) || row.peak <= 900 || row.peak > 32768 ||
            !Number.isSafeInteger(row.pictures) || (format === "mp4" ? row.pictures < 30 || row.pictures > 35 : row.pictures !== 0)) {
            return format + " missing decoded media or restart";
        }
    }
    return data.passed === true ? null : "studio reported failure";
}

if (process.argv[1] && realpathSync(process.argv[1]) === realpathSync(fileURLToPath(import.meta.url))) {
    const [exe,file] = process.argv.slice(2);
    if (!exe || !file || existsSync(file)) throw Error("Choose a packaged desktop and a new report path");
    const version = readFileSync("Cargo.toml","utf8").match(/^version = "([0-9.]+)"/m)?.[1];
    const os = {win32:"windows",darwin:"macos"}[process.platform];
    const arch = {arm64:"aarch64",x64:"x86_64"}[process.arch];
    const run = spawnSync(resolve(exe),["--check-media",resolve(file)],{stdio:"ignore",timeout:115000,windowsHide:true});
    let data;
    try {
        if (statSync(file).size <= 8192) data = JSON.parse(readFileSync(file,"utf8"));
    } catch { /* Handle incomplete output through the same fixed error. */ }
    const error = verifyMedia(data, version, os, arch);
    if (error || run.status !== 0) {
        console.error("::error title=Packaged media::" + (error ?? "studio terminated abnormally"));
        process.exitCode = 1;
    } else {
        console.log("::notice title=Packaged media::MP4, MP3, M4A and WAV passed native decoding and restart");
    }
}
