// Only bounded counts and fixed labels may enter public check annotations.
const stages = new Set(["opening", "ready", "priming", "voiced", "stalled", "resumed", "protected", "rejected", "rearmed", "returned"]);
const count = n => Number.isInteger(n) && n >= 0 && n <= 99999999;

function timing(r) {
    if (![r.space_waits,r.space_timeouts,r.max_late_us,r.max_delivery_gap_us].every(count) ||
        r.space_timeouts > r.space_waits) return null;
    return `waits ${r.space_waits}, timeouts ${r.space_timeouts}, max late ${r.max_late_us} us, max delivery gap ${r.max_delivery_gap_us} us`;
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
        if (r.stage !== "released" || r.gaps !== 0 || r.reconnects !== 0) {
            const stage = stages.has(r.stage) || r.stage === "released" ? r.stage : "unknown";
            return `${fps} fps ${stage}, queue ${r.buffered_ms} ms, breaks ${r.new_breaks}, gaps ${r.gaps}, reconnects ${r.reconnects}, protected ${r.protected_blocks}/9, ${timing(r)}`;
        }
        proof.line("Signal break evidence " + JSON.stringify({...r, version, os, arch}), version, os, arch);
    }
    return proof.missingProof() ?? (Object.hasOwn(report, "error") ? "studio reported failure" : null);
}

export class MicrophoneReports {
    #rates = new Set();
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
        const block = 48000 / fps;
        const reserve = os === "windows" ? 1920 : fps === 25 ? 2880 : 3840;
        if (this.#rates.has(fps) ||
            !version || r.version !== version || r.os !== os || r.arch !== arch ||
            !count(r.cut_48k) || !r.cut_48k || r.cut_48k % block !== 0 ||
            r.stage !== "released" || r.gaps !== 0 || r.reconnects !== 0 || !timing(r) || !r.max_delivery_gap_us ||
            r.new_breaks !== 1 || r.protected_blocks !== 9 ||
            r.same_connection !== true || r.relocked !== true || r.stale_rejected !== true ||
            r.confirmed_again !== true || r.voice_returned !== true ||
            r.recovery_dropped !== 7680 - block - reserve ||
            !count(r.dropped) || r.dropped <= r.recovery_dropped ||
            !Array.isArray(r.background_peaks) || r.background_peaks.length !== 3 ||
            !r.background_peaks.every(n => n === 125)) {
            this.#invalid = true;
            return;
        }
        this.#rates.add(fps);
    }

    missingProof() {
        return this.#invalid || this.#rates.size !== 2 ? "invalid or incomplete microphone recovery evidence" : null;
    }

    summary() {
        return "25 and 30 fps, one interruption each, nine protected blocks on three buses per rate, stale release rejected, voice returned after confirmation";
    }
}
