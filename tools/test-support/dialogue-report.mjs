// Combine the four warmed latency runs and a separate pre-onset cancellation run.
// Keep only the timings needed to reproduce the gate decisions.
import assert from "node:assert/strict";
import { existsSync, readdirSync, readFileSync } from "node:fs";
import { join } from "node:path";

const [root] = process.argv.slice(2);
assert.ok(root, "Specify the isolated ORANGE_TEST_NATIVE_EVIDENCE directory");
const groups = new Map();
let model, cancelled;
const ms = n => {
    assert.ok(Number.isSafeInteger(n) && n >= 0);
    return n;
};
const stats = values => {
    const sorted = [...values].sort((a,b) => a-b);
    assert.equal(sorted.length, 30);
    return { p50: sorted[14], p95: sorted[28] };
};
const read = file => JSON.parse(readFileSync(file, "utf8"));
for (const item of readdirSync(root, { withFileTypes: true })) {
    if (!item.isDirectory() || !item.name.startsWith("orange-voice-latency-")) continue;
    const dir = join(root, item.name);
    const early = join(dir, "cancellations.json");
    if (existsSync(early)) {
        assert.equal(cancelled, undefined);
        const c = read(early);
        model ??= c.model;
        assert.equal(c.model, model);
        assert.equal(c.measurements.length, 20);
        assert.ok(ms(c.peak) <= 2);
        assert.ok(ms(c.duration_ms) >= 12000 && ms(c.decoded_samples) >= c.duration_ms * 48 * 0.95);
        const delays = c.measurements.map(({ index, phase, interrupt_ms }, i) => {
            assert.equal(index, i+1);
            assert.equal(phase, i%2 === 0 ? "thinking" : "synthesizing");
            return ms(interrupt_ms);
        });
        cancelled = { duration_ms: c.duration_ms, decoded_samples: c.decoded_samples, peak: c.peak,
            thinking_ms: delays.filter((_,i) => i%2 === 0), synthesizing_ms: delays.filter((_,i) => i%2 === 1) };
        continue;
    }
    const summary = read(join(dir, "summary.json"));
    const { actor, input } = summary;
    model ??= summary.model;
    assert.equal(summary.model, model);
    assert.ok(["orange-duck","studio-fox"].includes(actor) && ["text","voice"].includes(input));
    const key = actor + "/" + input;
    assert.ok(!groups.has(key));
    const lines = readFileSync(join(dir,"turns.ndjson"), "utf8").trim().split(/\r?\n/);
    const turns = lines.map((line,i) => {
        const r = JSON.parse(line);
        assert.deepEqual([r.actor,r.input,r.model,r.index,r.question_index], [actor,input,model,i+1,i%10]);
        const a = ms(r.asr_ms), b = ms(r.synthesis_start_ms), c = ms(r.playback_start_ms), d = ms(r.onset_ms);
        assert.ok(a <= b && b <= c && c <= d && (input === "voice" ? a > 0 : a === 0));
        return [a,b-a,c-b,d-c,d,ms(r.interrupt_ms)];
    });
    const columns = ["asr","first_clause","synthesis_to_playback","playback_to_onset","onset","interrupt"];
    const times = Object.fromEntries(columns.map((name,i) => [name,stats(turns.map(t => t[i]))]));
    assert.deepEqual(times.onset, {p50:summary.onset_ms_p50,p95:summary.onset_ms_p95});
    assert.deepEqual(times.interrupt, {p50:summary.interrupt_ms_p50,p95:summary.interrupt_ms_p95});
    assert.equal(summary.onset_gate_passed, times.onset.p95 <= 3000);
    assert.equal(summary.interrupt_gate_passed, times.interrupt.p95 <= 250);
    groups.set(key, { actor, input, times_ms: times, onset_gate_passed: summary.onset_gate_passed,
        interrupt_gate_passed: summary.interrupt_gate_passed, columns_ms: columns, turns });
}
assert.equal(groups.size, 4);
assert.ok(cancelled);
const report = { model, input_source: "Windows synthetic Mandarin or text", output: "local programme events, RTMP loopback",
    percentile: "nearest rank", cancelled, groups: Array.from(groups.keys()).sort().map(k => groups.get(k)) };
console.log(JSON.stringify(report, null, 2).replace(/\[\s+\d+(?:,\s+\d+){5}\s+\]/g, row => row.replace(/\s+/g,"")));
