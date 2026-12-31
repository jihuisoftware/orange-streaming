// Parse only bounded aggregate routing evidence. Raw paths, clip names and
// arbitrary failure text must never appear in a public workflow annotation.
const positive = (v, max) => Number.isSafeInteger(v) && v > 0 && v <= max;
function route(r, host, arch) {
    if (r.os !== host || r.arch !== arch || r.preflight_connections !== 0 ||
        r.hidden_video_warning !== true || r.clean_overlay_warning !== true || r.recorded_peak !== 0 ||
        !positive(r.streamed_peak, 32768) || r.streamed_peak <= 500 ||
        r.landscape_live !== true || r.portrait_hidden !== true ||
        !positive(r.local_frames, 2000) || r.local_frames <= 80 ||
        !positive(r.remote_frames, 2000) || r.remote_frames <= 80 ||
        !positive(r.flash_changes, r.local_frames) || r.flash_changes < 4) return false;
    const validCount = n => Number.isSafeInteger(n) && n >= 0 && n <= 2000;
    if (!validCount(r.file_waits) || !validCount(r.file_completed) || r.encoder_skips !== 0 ||
        typeof r.file_pending !== "boolean" || r.file_completed + Number(r.file_pending) !== r.file_waits) return false;
    const monitor = r.monitor;
    if (monitor?.rate !== 48000 || monitor.blocks !== 75 || monitor.samples !== 144000 ||
        !positive(monitor.peak, 32768) || monitor.peak <= 500 ||
        !positive(monitor.audible_blocks, monitor.blocks) || monitor.audible_blocks < 2) return false;
    const plan = r.audio;
    for (const bus of ["stream", "monitor", "recording"]) {
        const mix = plan?.[bus];
        if (!Array.isArray(mix?.media) ||
            ["microphone", "system", "tone", "presenter"].some(k => mix[k] !== false)) return false;
        if (bus === "recording" ? mix.media.length !== 0 : mix.media.length !== 1 || mix.media[0] !== 1) return false;
    }
    if (host === "windows") return r.portrait_opening === null && r.portrait_reused === 0;
    const opening = r.portrait_opening;
    return opening?.ready === true && opening.frames === 25 && opening.renders === 1 &&
        positive(opening.elapsed_us, 5000000) && positive(r.portrait_reused, 2000) && r.portrait_reused >= 25;
}

export class RouteReports {
    #route;
    #capacity;
    #invalid = false;
    #stage;
    #metrics = "";
    #encoder = "";

    line(line, version, host, arch) {
        const mark = line.match(/(?:^| \.\.\. )Orange check > (route (?:rehearsal|receiver|source|monitor|shutdown|local decode|remote decode)|capacity review)$/);
        if (mark) {
            this.#stage = mark[1];
            this.#metrics = "";
            if (this.#stage === "capacity review" || this.#stage === "route rehearsal") this.#encoder = "";
        }
        const pcm = line.match(/(?:^| \.\.\. )Route monitor (\d{1,3}) (\d{1,3}) (\d{1,5})$/);
        if (this.#stage === "route monitor" && pcm && +pcm[2] <= +pcm[1] && +pcm[3] <= 32768) {
            this.#metrics = `monitor ${pcm[2]}/${pcm[1]} audible blocks, peak ${pcm[3]}`;
        }
        const record = line.match(/(?:^| \.\.\. )Route recording ([01]) (\d{1,4}) (\d{1,4})$/);
        const decode = line.match(/(?:^| \.\.\. )Route decode ([01]) (\d{1,4}) (\d{1,4}) (\d{1,5}) (\d{1,4})$/);
        const side = this.#stage === "route local decode" ? "0" : this.#stage === "route remote decode" ? "1" : "";
        if (record && record[1] === side && +record[3] <= +record[2]) {
            this.#metrics = `sealed ${record[3]}/${record[2]} parts`;
        }
        if (decode && decode[1] === side && +decode[3] <= +decode[2] && +decode[4] <= 32768 && +decode[5] <= +decode[3]) {
            this.#metrics = `${decode[2]} audio blocks, ${decode[3]} pictures, peak ${decode[4]}, flash changes ${decode[5]}`;
        }
        const match = line.match(/(?:^| \.\.\. )(Audio routes|Capacity review) (\{.*\})$/);
        if (!match || this.#invalid) return mark?.[1];
        try {
            const r = JSON.parse(match[2]);
            if (!version || r.version !== version) this.#invalid = true;
            if (match[1] === "Audio routes") {
                if (this.#route || !route(r, host, arch)) this.#invalid = true;
                else this.#route = r;
            } else if (this.#capacity || r.destinations !== 16 || r.loopback !== 1 ||
                r.network_kbps !== 38940 || r.total_kbps !== 41536 || r.minutes !== 240 ||
                r.network_bytes !== 70092000000 || r.recording_bytes !== 4672800000) {
                this.#invalid = true;
            } else this.#capacity = true;
        } catch {
            this.#invalid = true;
        }
        return mark?.[1];
    }

    encoder(measurement) {
        // The second source snapshot arrives after monitoring. Retain its
        // full interval counters rather than the initial two-picture sample.
        if (this.#stage === "route source" || this.#stage === "route monitor") this.#encoder = measurement;
    }

    get observation() {
        return [this.#metrics, this.#encoder].filter(Boolean).join(", ");
    }

    missingProof() {
        return !this.#invalid && this.#route && this.#capacity ? null : "missing, duplicate or invalid route evidence";
    }

    summary() {
        const r = this.#route;
        const base = `Silent recording ${r.local_frames} pictures, ${r.flash_changes} flash changes, hidden video on ${r.remote_frames} portrait pictures, audio peak ${r.streamed_peak}, monitor peak ${r.monitor.peak}, file pictures recovered ${r.file_completed}/${r.file_waits} at snapshot`;
        return r.portrait_opening
            ? base + `, prepared portrait in ${r.portrait_opening.elapsed_us} us, reused ${r.portrait_reused} pictures` : base;
    }
}
