// Only bounded counts and fixed labels may enter public check annotations.
const stages = new Set(["opening", "ready", "priming", "voiced", "stalled", "resumed", "protected", "rejected", "rearmed", "returned"]);
const count = n => Number.isInteger(n) && n >= 0 && n <= 99999999;

function protectedReads(r) {
    const gaps = r.protected_gaps_us;
    const breaks = r.breaks_at_block;
    if (!Array.isArray(gaps) || gaps.length !== 8 || !gaps.every(count) ||
        !Array.isArray(breaks) || breaks.length !== 9 || !breaks.every(count)) return null;
    const longest = Math.max(...gaps);
    const start = gaps.indexOf(longest) + 1;
    const extra = breaks.findIndex(n => n > 1);
    const summary = (longest ? `longest read gap ${longest} us at blocks ${start}-${start + 1}` : "no read interval") +
        (extra < 0 ? "" : `, extra break by block ${extra + 1}`);
    return {summary, passed: gaps.every(us => us > 0) && breaks.every(n => n === 1)};
}

function timing(r) {
    if (![r.space_waits,r.space_timeouts,r.max_late_us,r.max_delivery_gap_us].every(count) ||
        r.space_timeouts > r.space_waits) return null;
    return `waits ${r.space_waits}, timeouts ${r.space_timeouts}, max late ${r.max_late_us} us, max delivery gap ${r.max_delivery_gap_us} us`;
}

// Use only validated numbers for public success notices.
export function readIntervals(report) {
    return report.checks.map(r => {
        const reads = protectedReads(r);
        if (!reads?.passed || ![25,30].includes(r.fps)) return "incomplete reads";
        return `${r.fps} fps ${reads.summary}`;
    }).join(", ");
}

// Validate both rates independently of the desktop and worker exit codes.
// Expose only allow-listed stages and bounded numeric measurements on failure.
export function checkPackaged(report, version, os, arch) {
    if (!version || report?.version !== version || report.os !== os || report.arch !== arch ||
        report.source !== "synthetic_counter" || report.rate !== 48000 ||
        !count(report.elapsed_ms) || !Array.isArray(report.checks) || report.checks.length !== 2) {
        return "missing or incompatible microphone report";
    }
    const proof = new MicrophoneReports();
    for (const [index, fps] of [25, 30].entries()) {
        const r = report.checks[index];
        if (r?.fps !== fps || !timing(r) || !count(r.buffered_ms) || r.buffered_ms > 160 ||
            !count(r.gaps) || !count(r.reconnects) || !count(r.new_breaks) || !count(r.protected_blocks)) {
            return `invalid counters at ${fps} fps`;
        }
        const reads = protectedReads(r);
        if (!reads) return `invalid protected reads at ${fps} fps`;
        if (r.stage !== "released" || r.gaps !== 0 || r.reconnects !== 0 || r.new_breaks !== 1 || !reads.passed) {
            const stage = stages.has(r.stage) || r.stage === "released" ? r.stage : "unknown";
            return `${fps} fps ${stage}, queue ${r.buffered_ms} ms, breaks ${r.new_breaks}, gaps ${r.gaps}, reconnects ${r.reconnects}, protected ${r.protected_blocks}/9, ${timing(r)}, ${reads.summary}`;
        }
        proof.line("Signal break evidence " + JSON.stringify({...r, version, os, arch}), version, os, arch);
    }
    return proof.missingProof() ?? (Object.hasOwn(report, "error") ? "studio reported failure" : null);
}

export class MicrophoneReports {
    #rates = new Set();
    #reads = new Map();
    failure;
    #invalid = false;
    observation;

    line(line, version, os, arch) {
        const stage = line.match(/^Mic check (25|30) ([a-z]+) ([01]) (\d{1,3}) (\d{1,8}) (\d{1,8}) (\d{1,8}) (\d{1,8}) (\d{1,8})(?: (\d{1,8}) (\d{1,8}) (\d{1,8}) (\d{1,8}))?$/);
        if (stage && stages.has(stage[2])) {
            const [, fps, name, active, ms, breaks, reconnects, gaps, dropped, trim] = stage;
            if (+ms > 160 || +trim > +dropped) return;
            this.observation = `active ${active}, queue ${ms} ms, breaks ${breaks}, reconnects ${reconnects}, gaps ${gaps}, discarded ${dropped} including recovery ${trim}`;
            if (stage[10] !== undefined) {
                const [space_waits,space_timeouts,max_late_us,max_delivery_gap_us] = stage.slice(10).map(Number);
                const summary = timing({space_waits,space_timeouts,max_late_us,max_delivery_gap_us});
                if (summary) this.observation += ", " + summary;
            }
            return `${fps} fps ${name}`;
        }
        const match = line.match(/(?:^| \.\.\. )Signal break evidence (.*)$/);
        if (!match) return;
        let r;
        try { r = JSON.parse(match[1]); } catch { /* rejected below */ }
        const fps = r?.fps;
        if (![25, 30].includes(fps)) {
            this.#invalid = true;
            return;
        }
        const reads = protectedReads(r);
        const block = 48000 / fps;
        const reserve = os === "windows" ? 1920 : fps === 25 ? 2880 : 3840;
        if (this.#rates.has(fps) ||
            !version || r.version !== version || r.os !== os || r.arch !== arch ||
            !count(r.cut_48k) || !r.cut_48k || r.cut_48k % block !== 0 ||
            r.stage !== "released" || r.gaps !== 0 || r.reconnects !== 0 || !timing(r) || !r.max_delivery_gap_us ||
            !reads?.passed || r.new_breaks !== 1 || r.protected_blocks !== 9 ||
            r.same_connection !== true || r.relocked !== true || r.stale_rejected !== true ||
            r.confirmed_again !== true || r.voice_returned !== true ||
            r.recovery_dropped !== 7680 - block - reserve ||
            !count(r.dropped) || r.dropped <= r.recovery_dropped ||
            !Array.isArray(r.background_peaks) || r.background_peaks.length !== 3 ||
            !r.background_peaks.every(n => n === 125)) {
            this.#invalid = true;
            if (reads && timing(r) && count(r.new_breaks) && (stages.has(r.stage) || r.stage === "released")) {
                this.observation = `breaks ${r.new_breaks}, ${timing(r)}, ${reads.summary}`;
                this.failure ??= {stage:`${fps} fps ${r.stage}`,metric:this.observation};
                return this.failure.stage;
            }
            return;
        }
        this.#reads.set(fps, `${fps} fps ${reads.summary}`);
        this.#rates.add(fps);
    }

    missingProof() {
        return this.#invalid || this.#rates.size !== 2 ? "invalid or incomplete microphone recovery evidence" : null;
    }

    summary() {
        return "25 and 30 fps, one interruption each, nine protected blocks on three buses per rate, stale release rejected, voice returned after confirmation, " + [...this.#reads.values()].join(", ");
    }
}
