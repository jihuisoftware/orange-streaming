// Read the seven serial receiver trials. Never copy raw libtest or FFmpeg
// text to the Checks API, even when a panic comes from a shared helper.
const cases = new Map([
    ["window::recording_window_starts_and_seals_without_a_controller", "scheduled window"],
    ["window::recording_window_late_upstream_cannot_reopen_an_expired_run", "expired window"],
    ["detached_scene_seals_recording_and_both_outputs_without_a_desktop", "session deadline"],
    ["recording::detached_recording_timer_closes_only_the_file_and_preserves_both_publishers", "recording deadline"],
    ["start::scheduled_recording_starts_while_detached_without_reconnecting", "scheduled start"],
    ["start::scheduled_recording_on_relay_waits_for_upstream_headers_after_expiry", "late relay start"],
    ["recording::recording_deadline_while_waiting_does_not_close_the_relay_or_record_a_late_input", "idle deadline"],
]);
const between = (n, min, max) => Number.isSafeInteger(n) && n >= min && n <= max;
function media(m) {
    return between(m?.frames, 41, 90000) && between(m.audio_packets, 41, 180000) &&
        between(m.video_end_ms, 1, 3600000) && between(m.audio_end_ms, 1, 3600000) &&
        Math.abs(m.video_end_ms - m.audio_end_ms) <= 55;
}
function continued(r, file, min) {
    return r.detached === true && r.connections_preserved === true && media(file) &&
        Array.isArray(r.streams) && r.streams.length === 2 &&
        r.streams.every(s => media(s) && s.video_end_ms >= file.video_end_ms + min);
}

const checks = new Map([
    ["Recording window evidence", r => continued(r, r.local, 0) &&
        r.skips === 0 && r.retries === 0 && r.sealed === true && r.window_ms === 6000 &&
        between(r.delay_ms, 0, 500) && between(r.held_ms, 5300, 6300) &&
        between(r.held_ms + r.delay_ms, 5800, 6300) && between(r.local.video_end_ms, 4500, 6200) &&
        r.streams.every(s => s.video_end_ms > 9500)],
    ["Idle recording window", r => r.files === 0 && r.expired === true &&
        r.live_after_expiry === true && media(r.received)],
    ["Recording deadline evidence", (r, version) => r.version === version &&
        r.end_timer_preserved === true && between(r.elapsed_ms, 3998, 4500) && continued(r, r.local, 801)],
    ["Idle recording deadline", (r, version) => r.version === version && r.files === 0 &&
        r.published_after_expiry === true && media(r.receiver)],
    ["Recording start evidence", r => continued(r, r.recording, 2900) &&
        between(r.elapsed_ms, 2999, 3500) && r.skips === 0 && r.retries === 0],
    ["Scheduled relay evidence", r => r.idle_files === 0 && media(r.local) && media(r.received)],
    ["Timer packet evidence", (r, version) => r.version === version && r.decoded_files === 3 &&
        between(r.elapsed_ms, 5998, 6500) && between(r.wide_video_matched, 150, 1500) &&
        between(r.wide_audio_matched, 270, 3000) && r.wide_audio_matched === r.tall_audio_matched &&
        [r.detached, r.wide, r.tall].every(m => m?.frames === r.wide_video_matched &&
            m.aac === r.wide_audio_matched && between(m.peak, 101, 32768) &&
            Number.isFinite(m.end_gap_ms) && m.end_gap_ms >= 0 && m.end_gap_ms <= 120)],
]);

export class TimerReports {
    #reports = new Map();
    #error;
    observation;

    line(line, version) {
        const name = line.match(/^test production::tests::timed::([a-z_:]+) \.\.\./)?.[1];
        const stage = cases.get(name);
        if (stage) this.observation = undefined;
        const track = line.match(/(?:^| \.\.\. )Timer track (wide|tall|relay|local) (\d{1,6}) (\d{1,6}) (\d{1,9}) (\d{1,9}) (-?\d{1,9})$/);
        if (track) {
            const [, lane, frames, audio, videoError, audioError, gap] = track;
            this.observation = `${lane} ${frames} frames, ${audio} AAC packets, max cadence error ${videoError}/${audioError} us, video minus audio ${gap} us`;
        }
        const receipt = line.match(/(?:^| \.\.\. )([A-Z][a-z ]+) (\{.*\})$/);
        if (!receipt || !checks.has(receipt[1])) return stage;
        const [, key, data] = receipt;
        try {
            const r = JSON.parse(data);
            if (!version || this.#reports.has(key) || !checks.get(key)(r, version)) {
                this.#error ??= "invalid or duplicate " + key;
            } else {
                this.#reports.set(key, r);
            }
        } catch {
            this.#error ??= "invalid " + key;
        }
        return stage;
    }

    missingProof() {
        if (this.#error) return this.#error;
        for (const key of checks.keys()) {
            if (!this.#reports.has(key)) return "missing " + key;
        }
        return null;
    }

    summary() {
        const packets = this.#reports.get("Timer packet evidence");
        const start = this.#reports.get("Recording start evidence");
        const stop = this.#reports.get("Recording deadline evidence");
        const window = this.#reports.get("Recording window evidence");
        return `Seven timer cases, start ${start.elapsed_ms} ms, stop ${stop.elapsed_ms} ms, window delay ${window.delay_ms} ms, session ${packets.elapsed_ms} ms, matched ${packets.wide_video_matched} wide frames and ${packets.wide_audio_matched} AAC packets on each receiver`;
    }
}
