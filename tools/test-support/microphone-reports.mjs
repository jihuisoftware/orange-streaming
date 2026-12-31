// Only bounded counts and fixed labels may enter public check annotations.
const stages = new Set(["opening", "ready", "voiced", "stalled", "resumed", "protected", "rejected", "rearmed", "returned"]);
const count = n => Number.isInteger(n) && n >= 0 && n <= 99999999;

export class MicrophoneReports {
    #rates = new Set();
    #invalid = false;
    observation;

    line(line, version, os, arch) {
        const stage = line.match(/^Mic check (25|30) ([a-z]+) ([01]) (\d{1,3}) (\d{1,8}) (\d{1,8}) (\d{1,8}) (\d{1,8}) (\d{1,8})$/);
        if (stage && stages.has(stage[2])) {
            const [, fps, name, active, ms, breaks, reconnects, gaps, dropped, trim] = stage;
            if (+ms > 160 || +trim > +dropped) return;
            this.observation = `active ${active}, queue ${ms} ms, breaks ${breaks}, reconnects ${reconnects}, gaps ${gaps}, discarded ${dropped} including recovery ${trim}`;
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
