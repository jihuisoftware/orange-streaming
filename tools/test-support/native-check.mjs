// Add bounded, source-linked annotations to failed native checks. Do not
// copy panic text, operator data, command arguments or machine paths into
// the public Checks API. Child output still goes to the normal job log.
import { MicrophoneReports } from "./microphone-reports.mjs";
import { TimerReports } from "./timer-reports.mjs";
import { RouteReports } from "./audio-route-reports.mjs";
import { spawn } from "node:child_process";
import { readFileSync, realpathSync } from "node:fs";
import { resolve } from "node:path";
import { fileURLToPath } from "node:url";

const jobs = new Map([
    ["app", "Mac app"],
    ["windows-tests", "Windows workspace tests"],
    ["controls", "Playlist controls"],
    ["receivers", "Playlist receivers"],
    ["timers", "Timer receivers"],
    ["mic", "Mac microphone recovery"],
    ["windows-mic", "Windows microphone recovery"],
    ["routes", "Mac audio routing"],
    ["windows-routes", "Windows audio routing"],
    ["storage", "Mac recording isolation"],
    ["windows-storage", "Windows recording isolation"],
]);
const stages = new Set([
    "workspace tests", "release build", "package layout", "app signing",
    "profile round trip", "shared audio", "synthetic programme", "scene exchange",
    "local rehearsal", "deferred publishing", "automatic scenes", "playlist controls",
    "timer execution", "timer reports", "timer playback", "timer packet match",
    "end timers", "native encoding", "recordings", "archive",
    "worker lookup", "decoder lookup", "inventory", "playlist execution",
    "control reports", "receiver reports", "image creation", "initial recording",
    "storage pressure", "recording failure", "recording restart", "sender shutdown",
    "recording history", "part decoding", "receiver sync", "image detach",
]);
const gates = new Map([
    ["Native regression suite failed", "workspace tests"],
    ["Synthetic programme trial failed", "synthetic programme"],
    ["Audio continuity check failed", "shared audio"],
    ["Playlist test inventory changed. Check the control and receiver groups.", "inventory"],
]);

// Recognise workspace paths relative to the checkout only. An external
// dependency panic must never publish an absolute path from the build host.
function location(line) {
    const match = line.replaceAll("\\", "/").match(
        /(?:panicked at |--> )((?:apps|crates|tools)\/[a-zA-Z0-9_/-]+\.rs):([1-9]\d{0,5}):\d+:?\s*$/,
    );
    if (!match) return null;
    const [, file, row] = match;
    if (file.length > 170 || file.includes("//")) return null;
    try {
        if (realpathSync(file) !== resolve(file)) return null;
        if (Number(row) > readFileSync(file, "utf8").split("\n").length) return null;
    } catch {
        return null;
    }
    return { file, row: Number(row) };
}

// Only accept timings attached to the same peak. They cover a subset of
// the encoding interval, which also includes packet and history handling.
function phases(encode, fields) {
    const [pixels, submit, wait] = fields.map(Number);
    if (!(pixels + submit + wait <= encode)) return "";
    return `, pixels ${pixels} us, submit ${submit} us, wait ${wait} us`;
}

function opening([ready, lanes, us]) {
    if (ready === undefined || +ready > +lanes) return "";
    return `, opening ${ready}/${lanes} lanes ready in ${us} us`;
}
const count = n => Number.isSafeInteger(n) && n >= 0;
function validMovie(m) {
    return count(m?.frames) && m.frames > 125 && count(m.audio) && m.audio > 200 &&
        count(m.pairs) && m.pairs >= 5 && Number.isFinite(m.abs_p95_ms) &&
        m.abs_p95_ms >= 0 && m.abs_p95_ms <= 100;
}

function validStorage(r) {
    if (![r.parts, r.complete_parts, r.reserve_mib, r.free_before_mib, r.free_under_pressure_mib].every(count) ||
        r.complete_parts < 2 || r.parts < r.complete_parts || r.retries !== 0 ||
        r.reserve_mib < 1 || r.free_before_mib < r.reserve_mib) return false;
    if (r.fault === "sync") {
        if (r.parts !== 4 || r.complete_parts !== 3) return false;
    } else if (r.free_under_pressure_mib >= r.reserve_mib) return false;
    return [r.wide, r.tall, r.resumed].every(validMovie);
}

// Keep only validated case identifiers and numbers. The absolute trigger
// time, profile, worker output and media paths never appear in a notice.
function trial(name, r, version) {
    const fps = r?.fps;
    const files = r?.outputs;
    if (![25, 30].includes(fps) || r.background !== true ||
        !Array.isArray(files) || files.length !== 3 ||
        files.some(out => !Number.isSafeInteger(out?.frames) || out.frames <= 0)) return null;
    if (name === "Playlist end") {
        if (!version || r.version !== version || r.recording_sealed !== true ||
            r.reason !== "playlist_stop" || typeof r.recording_only_audio !== "boolean" ||
            !Number.isSafeInteger(r.stop) || files.some(out =>
                out.frames * (48000 / fps) !== r.stop ||
                out.audio_samples !== Math.ceil(r.stop / 1024) * 1024)) return null;
        if (r.recording_only_audio && (fps !== 30 || files.slice(0, 2).some(out =>
            !Number.isInteger(out.silent_peak) || out.silent_peak < 0 || out.silent_peak >= 4))) return null;
        return { key: r.recording_only_audio ? "private30" : "end" + fps };
    }
    const manual = name === "Operator hold";
    if (r.manual !== manual || r.releases !== (manual ? 2 : 0) || r.same_connections !== true ||
        !Number.isInteger(r.trigger_delay_ms) || r.trigger_delay_ms < 0 || r.trigger_delay_ms >= 500 ||
        files.some((out, i) => out.tall !== (i === 1))) return null;
    if (name === "Retimed list") {
        const cuts = r.cuts_48k;
        if (r.retimed !== 2 || !Array.isArray(cuts) || cuts.length !== 4 ||
            !cuts.every(t => Number.isSafeInteger(t) && t >= 0) ||
            [4, 2, 3].some((seconds, i) => cuts[i + 1] - cuts[i] !== seconds * 48000 ||
                files.some(out => out.spans?.[i + 1] !== seconds * fps))) return null;
        return { key: "retimed" + fps, delay: r.trigger_delay_ms };
    }
    return { key: (manual ? "hold" : "timed") + fps, delay: r.trigger_delay_ms };
}

export class NativeDiagnostics {
    #job;
    #timers;
    #mic;
    #media;
    #viewerBurst;
    #routes;
    #stage;
    #issues = new Map();
    #full = false;
    #reports = [];
    #backups = [];
    #trials = [];
    #cycle;
    #encoderWork = [];
    #observations = new Map();
    #arch;
    #version;

    constructor(job, arch = process.arch === "arm64" ? "aarch64" : "x86_64") {
        this.#arch = arch;
        if (!jobs.has(job)) throw new Error("Unknown native check");
        this.#job = job;
        if (job === "timers") this.#timers = new TimerReports();
        if (job === "mic" || job === "windows-mic") this.#mic = new MicrophoneReports();
        if (job === "routes" || job === "windows-routes") this.#routes = new RouteReports();
        this.#version = readFileSync("Cargo.toml", "utf8").match(/^version = "([0-9.]+)"/m)?.[1];
    }

    line(raw) {
        const line = raw.replace(/\x1b\[[0-9;]*m/g, "").trim();
        const mark = line.match(/(?:^| \.\.\. )Orange check > ([a-z ]+)$/)?.[1];
        if (stages.has(mark)) this.#stage = mark;
        if (this.#mic) this.#stage = this.#mic.line(line, this.#version, this.#job === "mic" ? "macos" : "windows", this.#arch) ?? this.#stage;
        if (this.#routes) this.#stage = this.#routes.line(line, this.#version, this.#job === "routes" ? "macos" : "windows", this.#arch) ?? this.#stage;
        if (this.#timers) this.#stage = this.#timers.line(line, this.#version) ?? this.#stage;
        if (gates.has(line)) this.#issues.set(gates.get(line), { stage: gates.get(line) });
        if (this.#job.endsWith("storage")) {
            if (/Disposable volume reached ENOSPC at [1-9]\d* bytes of padding$/.test(line)) {
                this.#full = true;
            }
            const report = line.match(/(?:^| \.\.\. )Storage (isolation|backup evidence) (\{.+\})$/);
            if (report) {
                const rows = report[1] === "isolation" ? this.#reports : this.#backups;
                if (rows.length >= 3) return;
                try {
                    rows.push(JSON.parse(report[2]));
                } catch {
                    rows.push(null);
                }
            }
        }
        if (this.#job === "receivers" && this.#trials.length < 10) {
            const match = line.match(/(?:^| \.\.\. )(Playlist end|Timed list|Operator hold|Retimed list) evidence (\{.+\})$/);
            if (match) {
                try {
                    this.#trials.push(trial(match[1], JSON.parse(match[2]), this.#version));
                } catch {
                    this.#trials.push(null);
                }
            }
        }
        // Plain integer counters only. Bind each measurement to its own
        // job and source so an unrelated diagnostic cannot inherit it.
        const scheduled = this.#timers && this.#stage === "scheduled start";
        if (this.#job.endsWith("storage") || this.#job === "app" || scheduled || this.#routes) {
            const picture = line.match(/(?:^| \.\.\. )Picture delivery ((?:-1|\d{1,9})(?: (?:-1|\d{1,9})){6})(?: (\d{1,9}) (\d{1,9})| -1 -1)?(?: vt (\d{1,9}) (\d{1,9}) (\d{1,9}))?(?: pre ([0-3]) ([1-3]) (\d{1,9}))?$/);
            if (picture && !(+picture[2] > +picture[3])) {
                this.#cycle = +picture[3] > 0 ? `reused ${picture[2]}/${picture[3]} pictures` + opening(picture.slice(7)) : undefined;
                const [parts, skips, lag, missed, late, dispatch, encode] = picture[1].split(" ");
                const file = scheduled ? "apps/desktop/src/production/tests/timed/start.rs"
                    : this.#job === "app" ? "apps/desktop/src/production/tests/deferred.rs"
                    : "apps/media-worker/tests/interop/storage_volume.rs";
                const detail = `parts ${parts}, skipped ${skips}, lagged ${lag}, encoder skips ${missed}, late ${late}, peak dispatch ${dispatch} us + encode ${encode} us` + phases(+encode, picture.slice(4)) + (this.#cycle ? `, ${this.#cycle}` : "");
                if (this.#routes) this.#routes.encoder(detail);
                else this.#observations.set(file, detail);
            }
        }
        // Publish only bounded numeric observations from receiver fixtures.
        // A missing counter (-1) must remain distinguishable from zero.
        if (this.#job === "receivers") {
            const audit = line.match(/(?:^| \.\.\. )Receiver recording audit ((?:\d{1,7} ){6}\d{1,7})$/);
            if (audit) {
                const [parts, sealed, encoder, faults, skipped, lagged, lost] = audit[1].split(" ").map(Number);
                if (sealed <= parts) this.#observations.set("apps/desktop/src/production/tests/rotation.rs",
                    `recording parts ${sealed}/${parts} sealed, encoder events ${encoder}, recording faults ${faults}, skipped ${skipped}, lagged ${lagged}, lost events ${lost}`);
            }
            const work = line.match(/(?:^| \.\.\. )Receiver encoder work (25|30) (\d{1,6}) (\d{1,6}) (-1|[012]) (\d{1,9})(?: (\d{1,6}))?(?: pre ([0-3]) ([1-3]) (\d{1,9}))?$/);
            if (work && this.#encoderWork.length < 6 && +work[3] > 0 && +work[2] <= +work[3] && +(work[6] ?? 0) <= +work[2]) {
                this.#encoderWork.push({fps:+work[1], reused:+work[2], replies:+work[3], hardware:+work[4], dispatch:+work[5], opening:opening(work.slice(7)), reentries:+(work[6] ?? 0)});
            }
            const audio = line.match(/(?:^| \.\.\. )Receiver audio boundary (25|30) (-?\d{1,7}) (-?\d{1,7})$/);
            const gap = line.match(/(?:^| \.\.\. )Receiver frame gap (25|30) ([01]) (-1|\d{1,6}) (-1|\d{1,6}) (\d{1,6}) (\d{1,6}) (\d{1,9})(?: vt (\d{1,9}) (\d{1,9}) (\d{1,9}))?$/);
            if (audio) this.#observations.set("finish.rs",
                `AAC ${audio[1]} fps, start ${audio[2]}, end ${audio[3]} samples from target`);
            if (gap) {
                const last = this.#encoderWork.at(-1);
                const detail = last?.fps === +gap[1]
                    ? `, picture reuse ${last.reused}/${last.replies}, hardware lanes ${last.hardware}, peak dispatch component ${last.dispatch} us${last.opening}`
                    : "";
                this.#observations.set("timing.rs",
                    `${gap[1]} fps, output ${gap[2]}, skipped ${gap[3]}, lagged ${gap[4]}, max encoder skips ${gap[5]}, late ${gap[6]}, peak encode ${gap[7]} us` + phases(+gap[7], gap.slice(8)) + detail);
            }
        }
        if (this.#job === "windows-tests" || this.#job === "app") {
            const media = line.match(/^Media preparation (mp4|mp3|m4a|unknown) (timeout|open|decoder|duration|track|format|clock|other) (\d{1,6})$/);
            if (media) this.#media = `${media[1]} preparation, ${media[2]}, ${media[3]} ms`;
        }
        if (this.#job === "windows-tests") {
            const burst = line.match(/^Viewer check after burst (\d{1,5}) (\d{1,6})$/);
            if (burst) this.#viewerBurst = `viewer check after burst, ${+burst[1] ? "SQLite " + burst[1] : "unclassified"}, ${burst[2]} ms`;
        }
        const at = location(line);
        if (at && this.#issues.size < 8) {
            const media = at.file === "crates/capture/tests/media.rs" ? this.#media :
                at.file === "crates/sessions/tests/history.rs" ? this.#viewerBurst : undefined;
            this.#viewerBurst = undefined;
            this.#media = undefined;
            const key = at.file + ":" + at.row + (this.#timers ? ":" + this.#stage : "") + (media ?? "");
            this.#issues.set(key, { ...at, stage: this.#stage, metric: media ?? this.#mic?.observation ?? this.#routes?.observation ?? this.#timers?.observation });
        }
    }

    // The Mac disk image must really fill and both destinations must be
    // verified. A successful cargo invocation with zero tests is insufficient.
    missingStorageProof() {
        if (!this.#job.endsWith("storage")) return null;
        const mac = this.#job === "storage";
        if (mac && !this.#full) return "missing ENOSPC evidence";
        if (this.#reports.length !== (mac ? 1 : 2)) return "wrong number of storage reports";
        const faults = new Set();
        for (const r of this.#reports) {
            if (!this.#version || r?.version !== this.#version || r.arch !== this.#arch ||
                r.os !== (mac ? "macos" : "windows")) return "wrong storage report version or host";
            if (!validStorage(r)) return "incomplete storage isolation";
            if (mac && (r.reserve_mib !== 32 || !["disk_full", "reserve"].includes(r.fault))) {
                return "unexpected image fault";
            }
            faults.add(r.fault);
        }
        if (!mac && !(faults.has("reserve") && faults.has("sync"))) {
            return "missing reserve or rollover fault";
        }
        if (!mac) {
            const [b] = this.#backups;
            if (this.#backups.length !== 1 || b?.version !== this.#version || b.os !== "windows" ||
                b.arch !== this.#arch || b.trigger !== "sync" || b.run !== 1 ||
                b.parts !== 4 || b.sealed !== 3 || !count(b.backup_frames) || b.backup_frames <= 50 ||
                b.recovered_copy !== true || b.timer_kept !== true || b.redacted !== true ||
                b.retries !== 0 || !validMovie(b.wide) || !validMovie(b.tall)) return "missing or invalid recording backup";
            const t = b.timing;
            if (t?.run !== b.run || t.cause !== b.trigger || t.from_part !== 3 || t.resumed_part !== 4 ||
                t.failure !== null || t.requested_idr !== true || !count(t.keyframe_ms) ||
                !count(t.elapsed_ms) || t.elapsed_ms < t.keyframe_ms || !count(t.discarded_video) ||
                !count(t.video_interval_ms) || t.video_interval_ms !== (t.discarded_video + 1) * 40) {
                return "inconsistent recording backup timing";
            }
        }
        return null;
    }

    missingProof() {
        if (this.#mic) return this.#mic.missingProof();
        if (this.#routes) return this.#routes.missingProof();
        if (this.#timers) return this.#timers.missingProof();
        if (this.#job !== "receivers") return this.missingStorageProof();
        const unique = new Set(this.#trials.map(t => t?.key));
        return this.#trials.length === 9 && unique.size === 9 && !unique.has(undefined)
            ? null : "incomplete or duplicate receiver evidence";
    }

    notices() {
        if (this.missingProof()) return [];
        const prefix = `::notice title=${jobs.get(this.#job)}::`;
        if (this.#mic) return [prefix + this.#mic.summary()];
        if (this.#routes) return [prefix + this.#routes.summary()];
        if (this.#timers) return [prefix + this.#timers.summary()];
        if (this.#job === "receivers") {
            const peak = Math.max(...this.#trials.map(t => t.delay ?? 0));
            const notices = [prefix + `Nine cases at 25 and 30 fps, peak scheduled delay ${peak} ms`];
            if (this.#encoderWork.length === 6) {
                const total = key => this.#encoderWork.reduce((sum, t) => sum + t[key], 0);
                const hardware = this.#encoderWork.map(t => t.hardware).join("/");
                notices.push(prefix + `Picture reuse ${total("reused")}/${total("replies")} frames, hardware lanes per trial ${hardware} (-1 unknown), IDR returns ${total("reentries")}`);
                const openings = this.#encoderWork.map(t => t.opening).filter(Boolean);
                if (openings.length) notices.push(prefix + "Preparation by trial" + openings.join(""));
            }
            return notices;
        }
        const notices = this.#reports.map(r => {
            const files = [r.wide, r.tall, r.resumed];
            const peak = Math.max(...files.map(m => m.abs_p95_ms));
            const pairs = files.reduce((n, m) => n + m.pairs, 0);
            return prefix + `${r.fault}, ${r.complete_parts}/${r.parts} parts sealed, ${pairs} AV pairs, worst P95 ${peak.toFixed(2)} ms, zero retries`;
        });
        if (this.#job === "windows-storage") {
            const t = this.#backups[0].timing;
            notices.push(prefix + `Automatic storage recovery, ${this.#backups[0].backup_frames} backup frames, one run, timer preserved, keyframe ${t.keyframe_ms} ms, audio confirmed by ${t.elapsed_ms} ms, discarded video packets ${t.discarded_video}`);
        }
        if (this.#cycle) notices.push(prefix + this.#cycle);
        return notices;
    }

    annotations(code) {
        const reason = code === 0 ? this.missingProof() : `process exit ${code}`;
        if (!reason) return [];
        const title = jobs.get(this.#job);
        const issues = [...this.#issues.values()];
        if (!issues.length) issues.push({ stage: this.#stage, metric: this.#mic?.observation });
        return issues.map(({ file, row, stage, metric }) => {
            // A panic on stderr can arrive before the failing rate's stdout.
            if (this.#mic?.failure) ({stage,metric} = this.#mic.failure);
            const position = file ? `file=${file},line=${row},` : "";
            const point = stage ? " / " + stage : "";
            // Include the line in the message too. Consumers without access
            // to job logs can retrieve the same details from check annotations.
            const source = file ? ` at ${file}:${row}` : "";
            const extra = file?.startsWith("apps/desktop/src/production/tests/rotation/")
                ? this.#observations.get(file.split("/").pop()) : metric ?? this.#observations.get(file);
            return `::error ${position}title=${title}::${title}${point}${source} (${reason})${extra ? " · " + extra : ""}`;
        });
    }
}

// Bound the parser independently of log volume, including one-line JSON
// dumps. Parse each stream separately so stderr cannot split a stdout line.
export function lines(consume) {
    let tail = "";
    return chunk => {
        const parts = (tail + chunk).split("\n");
        tail = parts.pop().slice(-2048);
        for (const line of parts) consume(line.slice(-2048));
    };
}

export async function run(job, executable, args) {
    const diagnostic = new NativeDiagnostics(job);
    const child = spawn(executable, args, {
        windowsHide: true,
        stdio: ["ignore", "pipe", "pipe"],
    });
    for (const [from, to] of [[child.stdout, process.stdout], [child.stderr, process.stderr]]) {
        const read = lines(line => diagnostic.line(line));
        from.setEncoding("utf8");
        from.on("data", read);
        from.on("end", () => read("\n"));
        from.pipe(to, { end: false });
    }
    const code = await new Promise(done => {
        child.once("error", () => done(127));
        child.once("close", status => done(status ?? 1));
    });
    const errors = diagnostic.annotations(code);
    if (errors.length) console.log("\n" + errors.join("\n"));
    else if (process.env.GITHUB_ACTIONS === "true") {
        for (const note of diagnostic.notices()) console.log(note);
    }
    return code || (errors.length ? 1 : 0);
}

if (process.argv[1] && realpathSync(process.argv[1]) === realpathSync(fileURLToPath(import.meta.url))) {
    const [job, executable, ...args] = process.argv.slice(2);
    process.exitCode = await run(job, executable, args);
}
