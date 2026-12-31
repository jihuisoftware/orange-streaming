// Independently check one complete local presenter trial. Print only
// numbers and fixed labels, never model names, prompts or filesystem paths.
import { readFileSync, realpathSync, statSync } from "node:fs";
import { fileURLToPath } from "node:url";

const phases = ["delivery_ms","first_clause_ms","synthesis_ms","playback_ms"];
const review = ["draft_ms","review_ms","resume_ms"];
const count = n => Number.isSafeInteger(n) && n >= 0;
const check = ok => { if (!ok) throw Error("invalid presenter timing series"); };
function rank(ordered, p) {
    return ordered[Math.ceil(ordered.length * p / 100) - 1];
}
function sum(row, keys) {
    return keys.reduce((total, key) => {
        check(count(row[key]));
        return total + row[key];
    },0);
}

export function summarize(data) {
    const speech = !Array.isArray(data);
    if (speech) check(data?.source === "synthetic Mandarin");
    const rows = speech ? data.samples : data;
    check(Array.isArray(rows) && rows.length >= 2 && rows.length <= 31);
    const keys = speech ? ["transcription_ms",...phases] : phases;
    // Older trials contain no context metadata. Never compare two
    // prompt windows as a single series when that metadata is present.
    const limit = rows[0]?.context_limit;
    if (limit !== undefined) check(count(limit) && limit >= 1 && limit <= 6);
    let generation = 0, sample = -1;
    const direct = [];
    for (const [i,row] of rows.entries()) {
        check(row && count(row.generation) && row.generation > generation);
        check(count(row.onset_sample_48k) && row.onset_sample_48k > sample);
        check(speech ? count(row.transcription_ms) : row.transcription_ms === null);
        check(count(row.onset_ms) && sum(row,keys) === row.onset_ms);
        generation = row.generation;
        sample = row.onset_sample_48k;
        check(row.reviewed === (i === rows.length - 1));
        check(row.context_limit === limit);
        if (limit === undefined) check(row.context_turns === undefined);
        else {
            check(count(row.context_turns) && row.context_turns <= Math.min(limit,i));
            if (!speech) check(row.context_turns === (row.reviewed ? 0 : Math.min(limit,i)));
        }
        if (row.preparation_ms != null) {
            check(count(row.preparation_ms) && !row.reviewed && i > limit && row.context_turns === limit);
            check(count(row.onset_ms + row.preparation_ms));
        }
        if (row.reviewed) {
            check(sum(row,review) === row.first_clause_ms);
        } else {
            check(review.every(k => row[k] === null));
            direct.push(row);
            direct.sort((a,b) => a.onset_ms - b.onset_ms);
        }
        check(row.direct_turns === direct.length &&
            row.p50_ms === rank(direct,50).onset_ms && row.p95_ms === rank(direct,95).onset_ms);
    }
    // Attribute the P95 to one observed turn, not a sum of marginal ranks.
    const turn = rank(direct,95);
    const summary = {};
    for (const k of [...keys,"onset_ms"]) {
        const values = direct.map(row => row[k]).sort((a,b) => a-b);
        summary[k] = {p50:rank(values,50),p95:rank(values,95),at_onset_p95:turn[k]};
    }
    const waits = direct.filter(r => r.preparation_ms != null).map(r => r.preparation_ms).sort((a,b) => a-b);
    const sequential = direct.map(r => r.onset_ms + (r.preparation_ms ?? 0)).sort((a,b) => a-b);
    return {input:speech ? "speech" : "typed",direct:direct.length,
        ...(limit === undefined ? {} : {context_limit:limit}),
        ...(waits.length ? {preparation:{completed_before_question:waits.length,
            p50_ms:rank(waits,50),p95_ms:rank(waits,95),sum_ms:waits.reduce((a,b)=>a+b,0),
            sequential_p95_ms:rank(sequential,95)}} : {}),
        full_window:direct.length === 30,over_3000_ms:direct.filter(r => r.onset_ms > 3000).length,
        onset_p95_generation:turn.generation,stages:summary,
        reviewed:Object.fromEntries([...review,"onset_ms"].map(k => [k,rows.at(-1)[k]]))};
}

// Audit the mixed-gap integration trial without exposing arbitrary report
// fields, paths, input text or model replies.
export function mixedSummary(rows, report) {
    const result = summarize(rows);
    check(result.input === "typed" && result.context_limit === 6 && result.direct === 30);
    check(report?.direct === result.direct && report.context_limit === result.context_limit &&
        report.distinct_prompts === true && report.duplicate_stable === true && report.clear_verified === true &&
        report.p50_ms === result.stages.onset_ms.p50 && report.p95_ms === result.stages.onset_ms.p95 &&
        report.review_ms === result.reviewed.review_ms && count(report.series_ms) && report.series_ms > 0);
    const p = report.preparation;
    check(p?.enabled === true && p.phase === "idle" && p.delay_ms === 1500 && p.ticket === null &&
        p.remaining_ms === null && p.attempts === 6 && p.completed === 6 && p.cancelled === 0 && p.skipped === 18);
    check(report.rapid === 7 && report.manual_skips === 6 && report.protected_holds === 5);
    check(Array.isArray(report.quiet_peaks) && report.quiet_peaks.length === 6 &&
        report.quiet_peaks.every(n=>count(n) && n<=8));
    check(Array.isArray(report.decoded_peaks) && report.decoded_peaks.length === rows.length &&
        report.decoded_peaks.every(n=>count(n) && n>500 && n<=32768));
    const groups = {rapid:[], manual:[], protected:[], idle:[]};
    for (let i=7;i<30;i++) {
        const group = ["manual","idle","protected","rapid"][i%4];
        check((rows[i].preparation_ms != null) === (group === "idle"));
        groups[group].push(rows[i].onset_ms);
    }
    return {delay_ms:p.delay_ms, attempts:p.attempts, completed:p.completed,
        skipped:p.skipped, cancelled:p.cancelled, series_ms:report.series_ms,
        direct_onset_ms:groups, reviewed_draft_ms:result.reviewed.draft_ms,
        quiet_intervals:report.quiet_peaks.length, decoded_replies:report.decoded_peaks.length};
}

function readReport(file) {
    const info=statSync(file);
    check(info.isFile() && info.size<=128*1024);
    return JSON.parse(readFileSync(file,"utf8"));
}

if (process.argv[1] && realpathSync(process.argv[1]) === realpathSync(fileURLToPath(import.meta.url))) {
    try {
        check(process.argv.length === 3 || process.argv.length === 4);
        const data=readReport(process.argv[2]);
        console.log(JSON.stringify(process.argv.length === 3 ? summarize(data) : mixedSummary(data,readReport(process.argv[3]))));
    } catch {
        console.error("Expected a complete presenter timing file and, optionally, its matching mixed-gap report");
        process.exitCode = 1;
    }
}
