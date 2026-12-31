// Independent release check. Do not print worker output, paths or error text.
import { spawnSync } from "node:child_process";
import { existsSync, readFileSync, statSync } from "node:fs";
import { resolve } from "node:path";
import { checkPackaged, readIntervals } from "./microphone-reports.mjs";

const [exe, file] = process.argv.slice(2);
if (!exe || !file || existsSync(file)) throw Error("Expected the packaged studio and a new report path");
const version = readFileSync("Cargo.toml", "utf8").match(/^version = "([0-9.]+)"/m)?.[1];
const os = process.platform === "win32" ? "windows" : "macos";
const arch = process.arch === "arm64" ? "aarch64" : "x86_64";
const run = spawnSync(resolve(exe), ["--check-microphone", resolve(file)], {
    windowsHide: true, timeout: 50000, stdio: "ignore",
});
let report;
try {
    if (statSync(file).size <= 8192) report = JSON.parse(readFileSync(file, "utf8"));
} catch { /* A crash or truncated report must still fail the check. */ }
const error = checkPackaged(report, version, os, arch);
if (error || run.status !== 0) {
    console.error("::error title=Packaged microphone protection::" + (error ?? "studio terminated abnormally"));
    process.exitCode = 1;
} else {
    console.log("::notice title=Packaged microphone protection::25 and 30 fps, 9 protected blocks per rate, fresh confirmation and source release verified, " + readIntervals(report));
}
