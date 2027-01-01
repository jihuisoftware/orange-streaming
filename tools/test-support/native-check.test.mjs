import { test } from "node:test";
import { audioFailure } from "./audio-diagnostics.mjs";
import { summarize, mixedSummary } from "./question-timing.mjs";
import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import { readFileSync } from "node:fs";
import { match as matchStage } from "./staged-match.mjs";
import { verifyMedia } from "./installed-media.mjs";
import { checkPackaged, readIntervals } from "./microphone-reports.mjs";
import { NativeDiagnostics, lines } from "./native-check.mjs";

const version = readFileSync("Cargo.toml", "utf8").match(/^version = "([0-9.]+)"/m)[1];
const source = "apps/media-worker/tests/interop/storage_volume.rs";
const launcher = "tools/test-support/native-check.mjs";

test("the timing breakdown follows the actual P95 question without including review", () => {
    const row = (generation, first, synth, p50, p95, reviewed=false) => ({
        generation, onset_sample_48k:generation*48000, reviewed, direct_turns:Math.min(generation,2),
        delivery_ms:10, transcription_ms:null, first_clause_ms:first, synthesis_ms:synth, playback_ms:20,
        onset_ms:first+synth+30, p50_ms:p50, p95_ms:p95,
        draft_ms:reviewed ? 300 : null,review_ms:reviewed ? 5000 : null,resume_ms:reviewed ? 10 : null,
    });
    const rows=[row(1,2300,100,2430,2430),row(2,100,2800,2430,2930),row(3,5310,200,2430,2930,true)];
    const context=rows.map((r,i)=>({...r,context_limit:2,context_turns:r.reviewed?0:i}));
    assert.equal(summarize(context).context_limit,2);
    for(const invalid of [{context_limit:6},{context_limit:undefined},{context_turns:0},{context_turns:4}]){
        assert.throws(()=>summarize([context[0],{...context[1],...invalid},context[2]]));
    }
    assert.throws(()=>summarize([context[0],context[1],{...context[2],context_turns:2}]));
    const result=summarize(rows);
    assert.equal(result.stages.first_clause_ms.p95,2300);
    assert.equal(result.stages.first_clause_ms.at_onset_p95,100);
    assert.equal(result.onset_p95_generation,2);
    assert.equal(result.full_window,false);
    assert.equal(result.over_3000_ms,0);
    assert.equal(result.reviewed.review_ms,5000);
    const speech={source:"synthetic Mandarin",model:"private",samples:rows.map(r=>({...r,
        transcription_ms:100,onset_ms:r.onset_ms+100,p50_ms:r.p50_ms+100,p95_ms:r.p95_ms+100}))};
    const report=summarize(speech);
    assert.equal(report.stages.onset_ms.p95,3030);
    assert.equal(report.over_3000_ms,1);
    assert.doesNotMatch(JSON.stringify(report),/private/);
    for(const patch of [{p95_ms:100},{direct_turns:3},{generation:1},{onset_sample_48k:1},
        {first_clause_ms:0},{review_ms:0},{transcription_ms:1},{delivery_ms:"private"}]){
        assert.throws(()=>summarize([rows[0],{...rows[1],...patch},rows[2]]));
    }
    assert.throws(()=>summarize(rows.slice(0,2)));
    assert.throws(()=>summarize([...rows.slice(0,2),{...rows[2],draft_ms:0}]));
});

test("history preparation is timed separately and cannot be attributed to a review", () => {
    const rows=[0,1,2,3].map(i=>({
        generation:i+1,onset_sample_48k:48000*i,reviewed:i===3,transcription_ms:null,
        context_limit:1,context_turns:i===0 || i===3 ? 0 : 1,direct_turns:Math.min(i+1,3),
        delivery_ms:1,first_clause_ms:800,synthesis_ms:99,playback_ms:100,
        review_ms:i===3?300:null,draft_ms:i===3?495:null,resume_ms:i===3?5:null,
        onset_ms:1000,p50_ms:1000,p95_ms:1000,preparation_ms:i===2?3200:null
    }));
    const proof=summarize(rows);
    assert.equal(proof.stages.onset_ms.p95,1000);
    assert.equal(proof.preparation.sequential_p95_ms,4200);
    assert.equal(proof.preparation.completed_before_question,1);
    for (const [index,value] of [[0,123],[1,123],[2,-4],[2,"private"],[3,3500]]) {
        const copy=structuredClone(rows);
        copy[index].preparation_ms=value;
        assert.throws(()=>summarize(copy));
    }
});

test("mixed follow-up evidence separates skipped work from cancelled inference", () => {
    const rows=Array.from({length:31},(_,i)=>({
        generation:i+1,onset_sample_48k:i*48000,reviewed:i===30,transcription_ms:null,
        context_limit:6,context_turns:i===30?0:Math.min(i,6),direct_turns:Math.min(i+1,30),
        delivery_ms:1,first_clause_ms:800,synthesis_ms:99,playback_ms:100,review_ms:i===30?300:null,
        draft_ms:i===30?495:null,resume_ms:i===30?5:null,onset_ms:1000,p50_ms:1000,p95_ms:1000,
        preparation_ms:i>6 && i%4===1?3300:null
    }));
    const report={direct:30,context_limit:6,distinct_prompts:true,duplicate_stable:true,clear_verified:true,
        p50_ms:1000,p95_ms:1000,review_ms:300,series_ms:100000,private:"hidden",
        rapid:7,manual_skips:6,protected_holds:5,quiet_peaks:Array(6).fill(0),decoded_peaks:Array(31).fill(4080),
        preparation:{enabled:true,phase:"idle",delay_ms:1500,ticket:null,remaining_ms:null,
            attempts:6,completed:6,cancelled:0,skipped:18}};
    const summary=mixedSummary(rows,report);
    assert.equal(summary.direct_onset_ms.idle.length,6);
    assert.equal(summary.direct_onset_ms.protected.length,5);
    assert.doesNotMatch(JSON.stringify(summary),/hidden/);
    for(const change of [{skipped:17},{attempts:7},{cancelled:1},{ticket:4},{delay_ms:0}]) {
        assert.throws(()=>mixedSummary(rows,{...report,preparation:{...report.preparation,...change}}));
    }
    for(const change of [{rapid:6},{manual_skips:0},{quiet_peaks:Array(6).fill(9)},{review_ms:0},{decoded_peaks:[]}]){
        assert.throws(()=>mixedSummary(rows,{...report,...change}));
    }
    rows[9].preparation_ms=null;
    assert.throws(()=>mixedSummary(rows,report));
});

test("shared audio failures expose the failing stage and numeric continuity counters only", () => {
    const report={error:"private\n::notice::do not print",programme:{
        instance:"private",verified_samples:75200,timeout_dropped:480,dropped:480,split_packets:1,prefix_samples:2400,
        gaps:0,max_read_gap_us:83500,max_late_us:42000,max_delivery_gap_us:73001,
        min_queued_ms:12,max_queued_ms:131,first_queued_ms:80,space_waits:3,space_timeouts:1,
    }};
    const failure=audioFailure(2,"programme",report);
    assert.match(failure,/round 2 .*reader timeout.*75200\/96000.*80\/12\/131 ms.*max read gap 83500 us.*73001 us.*42000 us/);
    assert.doesNotMatch(failure,/private|notice|\n/);
    assert.match(failure,/split packets 1, prefix samples 2400/);
    assert.match(audioFailure(1,"report",null),/report, no programme counters/);
    assert.match(audioFailure(3,"programme",{error:"节目采样点不连续"}),/sample sequence/);
    assert.match(audioFailure(1,"programme",{programme:{verified_samples:0,gaps:1}}),/programme gap/);
    for (const n of [1e15,-10,["private"],null,0.5,"private"]) {
        const msg=audioFailure(n,"private",{programme:{verified_samples:1,dropped:n}});
        assert.doesNotMatch(msg,/private|10000000|-10|0\.5/);
    }
});

function microphone(fps, os = "macos", extra = {}) {
    return "Signal break evidence " + JSON.stringify({
        fps, os, version, arch: "x86_64", new_breaks: 1, same_connection: true,
        stage:"released", gaps:0, reconnects:0, space_waits:1, space_timeouts:1, max_late_us:3127, max_delivery_gap_us:62700,
        protected_gaps_us: Array(8).fill(fps === 25 ? 40000 : 33333), breaks_at_block: Array(9).fill(1),
        cut_48k: 48000, protected_blocks: 9, background_peaks: [125, 125, 125],
        relocked: true, stale_rejected: true, confirmed_again: true, voice_returned: true,
        dropped: 6000, recovery_dropped: os === "windows" ? (fps === 25 ? 3840 : 4160) : (fps === 25 ? 1920 : 2240),
        ...extra,
    });
}

test("packaged media needs all four decoders and exact playback checks", () => {
    for (const [os,arch] of [["macos","aarch64"],["macos","x86_64"],["windows","x86_64"]]) {
        const data = {version, os, arch, source:"synthetic_media", rate:48000, passed:true, issue:null,
            checks:["mp4","mp3","m4a","wav"].map(format => ({format, issue:null, samples:67200,
                pictures:format === "mp4" ? 35 : 0, peak:2000, restarted:true, elapsed_ms:50}))};
        const verify = d => verifyMedia(d,version,os,arch);
        assert.equal(verify(data), null);
        for (const change of [{passed:false},{checks:data.checks.slice(1)},{version:"old"},{arch:"other"},{rate:44100},{issue:"private"}]) {
            assert.ok(verify({...data,...change}));
        }
        for (const change of [{pictures:1},{restarted:false},{peak:0},{samples:67199},{elapsed_ms:-1},{format:"mp4"},{issue:"private"}]) {
            const altered = structuredClone(data);
            Object.assign(altered.checks[1],change);
            assert.doesNotMatch(verify(altered),/private/);
        }
        data.checks[2].issue="prepare";
        assert.equal(verify(data),"m4a failed at prepare");
    }
    const workflow = readFileSync(".github/workflows/native.yml","utf8");
    assert.equal(workflow.split("node tools/test-support/installed-media.mjs ").length,3);
});

test("both studios exercise the packaged microphone check before the Cargo trial", () => {
    const workflow = readFileSync(".github/workflows/native.yml", "utf8").replaceAll("\r\n", "\n");
    const jobs = workflow.split("      - name: Relock a timed microphone after a stalled audio reader");
    assert.equal(jobs.length, 3);
    assert.ok(workflow.includes("--exact native::programme_runtime_drives_io_and_audio_ticks_together"));
    assert.ok(jobs[0].includes("run: node tools/test-support/microphone-check.mjs (Join-Path $env:ORANGE_PORTABLE 'orange-streaming.exe')"));
    assert.match(jobs[1], /packaged Mac studio\n +if: [^\n]+\n +run: \|\n[^]*node tools\/test-support\/microphone-check\.mjs "\$1"/);
});

test("the release proof requires two complete rates and keeps diagnostic text private", () => {
    for (const os of ["windows","macos"]) {
        const checks = [25,30].map(fps => JSON.parse(microphone(fps, os, {
            stage:"released", gaps:0, reconnects:0, buffered_ms:60,
        }).slice("Signal break evidence ".length)));
        const report = {version, os, arch:"x86_64", source:"synthetic_counter", rate:48000, elapsed_ms:2900, checks};
        const verify = r => checkPackaged(r, version, os, report.arch);
        assert.equal(verify(report), null);
        assert.match(readIntervals(report), /25 fps longest read gap 40000 us.*30 fps longest read gap 33333 us/);
        for (const change of [{version:"0"}, {arch:"unknown"}, {source:"device"}, {error:"private"},
            {checks:checks.slice(0,1)}, {checks:[...checks].reverse()}]) {
            assert.ok(verify({...report,...change}));
        }
        for (const change of [{stage:"rearmed"}, {stage:"private"}, {gaps:1}, {reconnects:1}, {buffered_ms:161},
            {confirmed_again:false}, {background_peaks:[125,124,125]}, {new_breaks:2}, {voice_returned:false}]) {
            const reason = verify({...report,checks:[checks[0],{...checks[1],...change}]});
            assert.ok(reason);
            assert.doesNotMatch(reason,/private/);
        }
    }
});

test("native microphone jobs require both rates on the requested host", () => {
    const commands = readFileSync(".github/workflows/native.yml", "utf8").split(/\r?\n/)
        .filter(line => /native-check\.mjs (?:windows-)?mic cargo test /.test(line));
    assert.equal(commands.length, 2);
    for (const [job, os] of [["mic", "macos"], ["windows-mic", "windows"]]) {
        assert.ok(commands.some(line => line.includes(" " + job + " cargo test ") &&
            line.endsWith("--ignored --exact --nocapture mixer::mutes::tests::timed_microphone_relocks_after_a_stalled_subscriber_without_a_device_reconnect")));
        const d = new NativeDiagnostics(job, "x86_64");
        assert.equal(d.annotations(0).length, 1);
        d.line(microphone(25, os));
        assert.equal(d.annotations(0).length, 1);
        d.line(microphone(30, os));
        assert.deepEqual(d.annotations(0), []);
        assert.match(d.notices()[0], /voice returned/);
        assert.equal(d.annotations(101).length, 1);
        d.line(microphone(25, os));
        assert.equal(d.annotations(0).length, 1);
    }
});

test("microphone proof cannot hide bus leakage, a second break or missing speech", () => {
    for (const extra of [{ background_peaks: [125, 126, 125] }, { protected_blocks: 8 }, { new_breaks: 2 },
        { version: "0" }, { arch: "aarch64" }, { os: "windows" }, { cut_48k: 1919 }, { stale_rejected: false },
        { stage:"priming" }, { space_timeouts:2 }, { max_late_us:-1 }, { max_delivery_gap_us:0 },
        { protected_gaps_us: Array(8).fill(0) }, { protected_gaps_us: Array(7).fill(40000) },
        { breaks_at_block: [1,1,1,1,2,2,2,2,2] }, { breaks_at_block: Array(8).fill(1) },
        { recovery_dropped: 0 }, { dropped: 2240 }, { voice_returned: false }, { fps: { toString: 0 } }]) {
        const d = new NativeDiagnostics("mic", "x86_64");
        d.line(microphone(25));
        d.line(microphone(30, "macos", extra));
        assert.match(d.annotations(0)[0], /incomplete microphone/);
    }
});

test("protected reads locate a late block without exposing arbitrary payloads", () => {
    const extra = {stage:"protected", buffered_ms:90, new_breaks:3, max_late_us:143763,
        protected_gaps_us:[40000,140500,40000,41000,40000,41000,39000,40000],
        breaks_at_block:[1,1,2,2,3,3,3,3,3]};
    const first = microphone(25, "macos", extra);
    const second = microphone(30, "macos", {buffered_ms:80});
    const checks = [first,second].map(line => JSON.parse(line.slice("Signal break evidence ".length)));
    const report = {version,os:"macos",arch:"x86_64",source:"synthetic_counter",rate:48000,elapsed_ms:2000,checks};
    const message = /25 fps protected.*140500 us at blocks 2-3, extra break by block 3/;
    assert.match(checkPackaged(report,version,"macos","x86_64"), message);
    const d = new NativeDiagnostics("mic","x86_64");
    d.line("thread 'private' panicked at apps/media-worker/src/mixer/mutes/tests.rs:49:5:");
    d.line(first);
    d.line(second);
    assert.match(d.annotations(101)[0],message);
    for (const bad of ["private",999999999,-1,null]) {
        checks[0].protected_gaps_us[1] = bad;
        assert.equal(checkPackaged(report,version,"macos","x86_64"),"invalid protected reads at 25 fps");
    }
});

test("fresh voice failures retain timing on both the packaged and debug checks", () => {
    const checks = [25,30].map(fps => JSON.parse(microphone(fps,"macos", {buffered_ms:60}).slice("Signal break evidence ".length)));
    Object.assign(checks[1], {stage:"priming",new_breaks:1,protected_blocks:0});
    const report = {version,os:"macos",arch:"x86_64",source:"synthetic_counter",rate:48000,elapsed_ms:2100,checks};
    const failure = checkPackaged(report,version,"macos","x86_64");
    assert.match(failure,/30 fps priming.*protected 0\/9.*waits 1, timeouts 1.*3127 us.*62700 us/);
    checks[1].max_late_us = "private";
    assert.doesNotMatch(checkPackaged(report,version,"macos","x86_64"),/private/);
    const d = new NativeDiagnostics("mic");
    d.line("Mic check 30 priming 0 106 1 0 0 480 0 1 1 3127 62700");
    d.line("Mic check 30 priming 0 106 1 0 0 480 0 1 1 999999999 private");
    const [note] = d.annotations(101);
    assert.match(note,/30 fps priming.*queue 106 ms.*waits 1.*3127 us.*62700 us/);
    assert.doesNotMatch(note,/private|999999999/);
});

test("microphone failures publish fixed stage labels and bounded counters only", () => {
    for (const panic of [false, true]) {
        const d = new NativeDiagnostics("mic");
        d.line("Mic check 30 resumed 1 80 1 0 0 2500 2240");
        d.line("Mic check 25 private 1 80 1 0 0 2500 2240");
        d.line("Mic check 25 stalled 1 161 1 0 0 2500 2240");
        d.line("Signal break evidence private secret");
        if (panic) d.line("thread 'private' panicked at apps/media-worker/src/mixer/mutes/tests.rs:42:5:");
        const annotation = d.annotations(101)[0];
        assert.match(annotation, /30 fps resumed.*queue 80 ms.*recovery 2240/);
        if (panic) assert.match(annotation, /tests\.rs:42/);
        assert.doesNotMatch(annotation, /private|secret|stalled/);
    }
});

test("the Windows silent-highlight gate runs both live rates after packaging", () => {
    const workflow = readFileSync(".github/workflows/native.yml", "utf8").replaceAll("\r\n", "\n");
    const header = "      - name: Export silent highlights during dual publishing\n        run: |\n";
    const step = workflow.split(header);
    assert.equal(step.length, 2);
    assert.ok(step[0].includes("FFMPEG_BIN=") && step[0].includes("ORANGE_PORTABLE="));
    const script = step[1].split("\n      - name:")[0];
    assert.ok(script.split("\n").every(line => line.startsWith("          ")));
    assert.ok(script.includes("--ignored --exact --nocapture --test-threads=1 production::tests::clean::replay::saved_replay_stays_private_while_both_outputs_and_recording_continue"));
    assert.ok(script.includes("foreach ($fps in 25, 30)") && script.includes("silent_highlight.peak -ne 0"));
});

test("the packaged Windows recording check exercises a long destination and the native player", () => {
    const workflow = readFileSync(".github/workflows/native.yml", "utf8").replaceAll("\r\n","\n");
    const parts = workflow.split("      - name: Record and decode media in a deep Windows directory\n        run: |\n");
    assert.equal(parts.length, 2);
    assert.ok(parts[0].includes("ORANGE_PORTABLE="));
    const script = parts[1].split("\n      - name:")[0];
    assert.ok(script.includes("--ignored --exact --nocapture --test-threads=1 production::tests::clean::replay::paths::deep_recording_directory_supports_replay_remux_recovery_and_silent_highlights"));
    for (const field of ["directory_units -lt 310","parts -ne 1","silent_peak -ne 0","replay_peak -le 500","remux_and_recovery_match -ne $true"]) {
        assert.ok(script.includes(field));
    }
});

test("media startup diagnostics retain each failing fixture without paths or arbitrary messages", () => {
    for (const job of ["windows-tests","app"]) {
        const d = new NativeDiagnostics(job);
        for (const line of ["mp4 open 10", "mp3 timeout 12001", "m4a decoder 9"]) {
            d.line("Media preparation " + line);
            d.line("Media preparation private decoder 42");
            d.line("Media preparation m4a private 33");
            d.line("Media preparation mp4 open 999999999");
            d.line("thread 'test' panicked at crates/capture/tests/media.rs:64:3:");
        }
        d.line("thread 'test' panicked at crates/capture/tests/media.rs:96:3:");
        const issues = d.annotations(101);
        assert.equal(issues.length,4);
        assert.match(issues[0], /mp4 preparation, open, 10 ms/);
        assert.match(issues[1], /mp3 preparation, timeout, 12001 ms/);
        assert.match(issues[2], /m4a preparation, decoder, 9 ms/);
        assert.doesNotMatch(issues[3], /preparation/);
        assert.doesNotMatch(issues.join(""), /private|999999999/);
    }
});

test("Windows workspace errors retain the repository location and exit status", () => {
    const d = new NativeDiagnostics("windows-tests");
    d.line("thread 'private' (123) panicked at crates\\capture\\src\\audio.rs:38:5:");
    d.line("private assert message");
    assert.deepEqual(d.annotations(0), []);
    assert.deepEqual(d.notices(), []);
    const notes = d.annotations(101);
    assert.equal(notes.length, 1);
    assert.match(notes[0], /file=crates\/capture\/src\/audio.rs,line=38,.*Windows workspace tests.*process exit 101/);
    assert.doesNotMatch(notes[0], /private/);
});

test("burst failures publish only a bounded code and time for the session test", () => {
    for (const [line, file, expected] of [
        ["Viewer check after burst 5 5003", "sessions/tests/history", true],
        ["Viewer check after burst 5 5003 private", "sessions/tests/history", false],
        ["Viewer check after burst 5 5003", "capture/src/audio", false],
    ]) {
        const d = new NativeDiagnostics("windows-tests");
        d.line(line);
        d.line("thread 'private' panicked at crates/" + file + ".rs:52:6:");
        d.line("thread 'private' panicked at crates/sessions/tests/history.rs:62:6:");
        const notes = d.annotations(101);
        assert.equal(notes[0].includes("viewer check after burst, SQLite 5, 5003 ms"), expected);
        assert.doesNotMatch(notes.join(" "), /private/);
        assert.doesNotMatch(notes[1], /viewer check/);
    }
});

test("both native routing jobs actually launch the same two Cargo tests", () => {
    const workflow = readFileSync(".github/workflows/native.yml", "utf8");
    const commands = workflow.split(/\r?\n/).map(line => line.trim())
        .filter(line => /^node .*native-check\.mjs (?:windows-)?routes /.test(line));
    assert.equal(commands.length, 2);
    for (const [job, target] of [["windows-routes", []], ["routes", ["--target", '"$host"']]]) {
        const command = commands.find(line => line.startsWith(`node ${launcher} ${job} `));
        assert.ok(command, job);
        const args = command.split(/\s+/).slice(3);
        assert.deepEqual(args.slice(0, 2 + target.length), ["cargo", "test", ...target]);
        const separator = args.indexOf("--");
        assert.deepEqual(args.slice(2 + target.length, separator),
            ["--locked", "-p", "orange-media-worker", "--test", "interop"]);
        assert.deepEqual(args.slice(separator + 1).sort(), [
            "--ignored", "--exact", "--nocapture", "--test-threads=1",
            "preflight::audio_review_matches_decoded_stream_and_recording",
            "preflight::estimates_network_and_storage_before_publishing",
        ].sort());
    }
});

function routes(mac, change = () => {}) {
    const d = new NativeDiagnostics(mac ? "routes" : "windows-routes", "x86_64");
    const bus = media => ({media, microphone:false, system:false, presenter:false, tone:false});
    const audio = {version, os:mac ? "macos" : "windows", arch:"x86_64",
        audio:{stream:bus([1]), monitor:bus([1]), recording:bus([])},
        preflight_connections:0, hidden_video_warning:true, clean_overlay_warning:true, landscape_live:true, portrait_hidden:true,
        monitor:{rate:48000, blocks:75, samples:144000, audible_blocks:9, peak:4096},
        local_frames:103, remote_frames:102, flash_changes:8, streamed_peak:4160, recorded_peak:0,
        file_waits:1, file_completed:1, file_pending:false, encoder_skips:0,
        portrait_reused:mac ? 90 : 0,
        portrait_opening:mac ? {ready:true, renders:1, frames:25, elapsed_us:204010} : null};
    const capacity = {version, destinations:16, loopback:1, minutes:240, network_kbps:38940,
        total_kbps:41536, network_bytes:70092000000, recording_bytes:4672800000};
    change(audio,capacity);
    d.line("test preflight ... Audio routes " + JSON.stringify(audio));
    d.line("Capacity review " + JSON.stringify(capacity));
    return d;
}

test("route checks require both decoded views, separate mixes and the full offline estimate", () => {
    for (const mac of [false,true]) {
        const d = routes(mac);
        assert.deepEqual(d.annotations(0),[]);
        assert.match(d.notices()[0], /103 pictures.*102 portrait pictures, audio peak 4160/);
        assert.match(d.notices()[0], /file pictures recovered 1\/1/);
        assert.deepEqual(routes(mac,a=>{a.file_pending=true; a.file_completed=0;}).annotations(0),[]);
        if (mac) assert.match(d.notices()[0], /prepared portrait in 204010 us, reused 90 pictures/);
        for (const change of [
            a => delete a.monitor, a => a.monitor.rate=44100, a => a.monitor.blocks=74,
            a => a.monitor.samples=144001, a => a.monitor.audible_blocks=1, a => a.monitor.audible_blocks=76,
            a => a.monitor.peak=500, a => a.monitor.peak=32769, a => a.clean_overlay_warning=false,
            a => a.recorded_peak=1, a => a.streamed_peak=500, a => a.flash_changes=3,
            a => a.file_waits=-1, a => a.file_completed=0, a => a.file_pending="false", a => a.encoder_skips=1,
            a => a.landscape_live=false, a => a.portrait_hidden=false,
            a => a.audio.recording.media.push(1), a => a.audio.stream.microphone=true,
            a => a.version="old", a => a.local_frames=80, a => a.remote_frames="81",
            (a,c) => c.network_bytes=0, (a,c) => c.network_kbps=39999,
        ]) {
            assert.match(routes(mac,change).annotations(0)[0],/invalid route evidence/);
        }
        d.line('Capacity review {}');
        assert.equal(d.notices().length,0);
    }
    assert.match(routes(true,a=>a.portrait_opening.ready=false).annotations(0)[0],/invalid route/);
    assert.match(routes(true,a=>a.portrait_reused=0).annotations(0)[0],/invalid route/);
    assert.match(new NativeDiagnostics("routes").annotations(0)[0],/missing/);
});

test("the staged and prepared subscriber checks run in native workflows", () => {
    const workflow = readFileSync(".github/workflows/native.yml", "utf8").replaceAll("\r\n","\n");
    assert.ok(workflow.includes("node tools/test-support/staged-output.mjs $env:ORANGE_OUTPUT_TEST_HOME"));
    assert.match(workflow,/Decode a prepared sweep from both subscriber entry points\n +run: \|\n +\$report = .*--exact --nocapture native::parallel::still::decode::joins::static_work_decodes_prepared_motion_for_midcycle_subscribers/);
    assert.ok(workflow.includes("grep -c 'Prepared join evidence {'"));
});

test("staged publication matches repeated content at its actual start on both clocks", () => {
    const video = t => ({pts_time:t, data_hash:"key"});
    const audio = t => ({dts_time:t, data_hash:"tone"});
    const source = {video:[video(0),video(1),video(2)], audio:[audio(.01),audio(1.01),audio(2.01)]};
    const receiver = {video:[video(0),video(1)], audio:[audio(.01),audio(1.01)]};
    const report = matchStage(source, receiver, 1000);
    assert.equal(report.first_video, 1);
    assert.equal(report.first_audio, 1);
    assert.throws(() => matchStage(source,receiver,undefined));
    assert.throws(() => matchStage(source,receiver,1500));
    assert.throws(() => matchStage(source,receiver,2000));
    source.video[2].data_hash = "other";
    assert.throws(() => matchStage(source,receiver,1000));
    assert.equal(matchStage(source,receiver,1000,false).first_audio,1);
    source.audio[2].data_hash = "other";
    assert.throws(() => matchStage(source,receiver,1000,false));
});

test("a later encoder observation supersedes the opening metrics on a recording failure", () => {
    const d = new NativeDiagnostics("routes");
    d.line("Orange check > route source");
    d.line("Picture delivery 1 0 0 0 0 81 17200 1 2 vt 421 15000 21 pre 1 1 200040");
    d.line("Orange check > route monitor");
    d.line("Picture delivery 5 0 0 4 3 81 72000 93 208 vt 421 70508 21 pre 1 1 200040");
    d.line("Orange check > route local decode");
    d.line("Route recording 0 5 5");
    d.line("thread 'test' panicked at apps/media-worker/tests/interop/preflight.rs:504:11:");
    const [note] = d.annotations(101);
    assert.match(note,/sealed 5\/5 parts, parts 5, skipped 0, lagged 0, encoder skips 4, late 3/);
    assert.doesNotMatch(note,/17200/);
});

test("monitor errors show only bounded measurements for the active stage", () => {
    const d = new NativeDiagnostics("routes");
    d.line("Orange check > route monitor");
    d.line("Route monitor 75 1 512");
    d.line("Route monitor 75 80 38000");
    d.line("Route monitor 75 8 1234 private");
    d.line("thread 'private' panicked at apps/media-worker/tests/interop/preflight.rs:358:1:");
    const [issue] = d.annotations(101);
    assert.match(issue, /route monitor.*monitor 1\/75 audible blocks, peak 512/);
    assert.doesNotMatch(issue, /38000|1234|private/);
});

test("route failures retain only numeric evidence for the right decoder and source", () => {
    const d = new NativeDiagnostics("routes");
    d.line("Orange check > route source");
    d.line("Picture delivery 2 4 0 4 1 81 72000 93 108 vt 421 70508 21 pre 1 1 200040");
    d.line("Orange check > route local decode");
    d.line("Route recording 0 2 2");
    d.line("Route recording 1 2 0");
    d.line("Route recording 0 3 0 private");
    d.line("thread 'private' panicked at apps/media-worker/tests/interop/preflight.rs:410:11:");
    d.line("Orange check > route remote decode");
    d.line("Route decode 1 102 100 400 0");
    d.line("Route decode 1 102 100 400 0%0A::warning");
    d.line("thread 'private' panicked at apps/media-worker/tests/interop/preflight.rs:413:2:");
    d.line("Orange check > capacity review");
    d.line("thread 'private' panicked at apps/media-worker/tests/interop/preflight.rs:320:3:");
    const [local,stream,offline] = d.annotations(101);
    assert.match(local,/route local decode.*sealed 2\/2 parts.*submit 70508 us.*opening 1\/1/);
    assert.match(stream,/route remote decode.*102 audio blocks, 100 pictures, peak 400/);
    assert.doesNotMatch(offline,/sealed|peak|opening/);
    assert.doesNotMatch(local + stream + offline,/private|warning|%/);
});


test("link a Rust failure to a checked-in source without copying the assertion or thread", () => {
    const d = new NativeDiagnostics("app");
    const feed = lines(line => d.line(line));
    feed("Orange check > shared au");
    feed("dio\r\nthread 'private-room' (45) panicked at " + source.replaceAll("/", "\\"));
    feed(":40:11:\nprivate assertion\nleft: 92304\n");
    const [annotation] = d.annotations(101);
    assert.equal(annotation,
        `::error file=${source},line=40,title=Mac app::Mac app / shared audio at ${source}:40 (process exit 101)`);
    assert.deepEqual(d.annotations(0), []);
});

test("exclude external locations, invented steps, invalid rows and command syntax", () => {
    const d = new NativeDiagnostics("receivers");
    d.line("Orange check > playlist execution");
    for (const path of ["/Users/private/f.rs", "C:\\private\\f.rs", "apps/../private.rs",
        "apps/invented.rs", "apps/a,title=x.rs", "apps/a%0A.rs"]) {
        d.line("Orange check > private stage");
        d.line("thread 'private' panicked at " + path + ":1:2:");
    }
    d.line(`thread 'private' panicked at ${source}:999999:1:`);
    assert.deepEqual(d.annotations(1), [
        "::error title=Playlist receivers::Playlist receivers / playlist execution (process exit 1)",
    ]);
});

test("deduplicate failures, limit reports and retain a deferred build gate", () => {
    const d = new NativeDiagnostics("app");
    d.line("Orange check > workspace tests");
    for (let i = 1; i <= 20; i++) {
        d.line(`  --> ${source}:${i}:10`);
        d.line(`  --> ${source}:${i}:10`);
    }
    d.line("Orange check > recordings");
    d.line("Native regression suite failed");
    const notes = d.annotations(1);
    assert.equal(notes.length, 9);
    assert.ok(notes.every(line => line.includes("workspace tests")));
    assert.ok(notes[7].includes("line=8,"));
});

test("recording segment diagnostics are bounded and specific to the playlist audit", () => {
    const d = new NativeDiagnostics("receivers");
    const path = "apps/desktop/src/production/tests/rotation";
    d.line("Receiver recording audit 3 2 4 1 7 0 2");
    d.line("Receiver recording audit 1 4 9 9 9 9 9");
    d.line("Receiver recording audit 1 1 9 9 9 9 9 private");
    d.line("thread 'private' panicked at " + path + ".rs:38:5:");
    d.line("thread 'private' panicked at " + path + "/timing.rs:30:9:");
    const [audit, other] = d.annotations(1);
    assert.match(audit, /recording parts 2\/3 sealed, encoder events 4, recording faults 1, skipped 7, lagged 0, lost events 2/);
    assert.doesNotMatch(other, /recording parts/);
    assert.doesNotMatch(audit, /private/);
});

test("receiver failure annotations attach only the matching numeric measurements", () => {
    const d = new NativeDiagnostics("receivers");
    const root = "apps/desktop/src/production/tests/rotation";
    d.line("Receiver audio boundary 30 2112 -1025");
    d.line("Receiver audio boundary 30 1 2 private-file");
    d.line("Receiver encoder work 25 60 410 1 83");
    d.line("Receiver encoder work 25 999 410 1 83");
    d.line("Receiver encoder work 25 60 410 2 83 private");
    d.line("Receiver frame gap 25 1 3 0 3 1 71234");
    d.line("Receiver frame gap 25 1 0 0 0 0 0%0A::warning");
    d.line("thread 'private' panicked at " + root + "/finish.rs:20:9:");
    d.line("thread 'private' panicked at " + root + "/timing.rs:30:9:");
    const [audio, video] = d.annotations(1);
    assert.match(audio, /start 2112, end -1025 samples/);
    assert.match(video, /skipped 3, lagged 0, max encoder skips 3, late 1, peak encode 71234 us/);
    assert.match(video, /picture reuse 60\/410, hardware lanes 1, peak dispatch component 83 us/);
    assert.doesNotMatch(audio + video, /private|warning|%/);
});

test("VideoToolbox phases belong to one peak and cannot exceed its cost", () => {
    const path = "apps/desktop/src/production/tests/rotation/timing.rs";
    for (const [job, file, row] of [
        ["receivers", path, "Receiver frame gap 25 0 1 0 2 1 70001"],
        ["storage", source, "Picture delivery 1 1 0 2 1 90 70001 100 201"],
        ["app", "apps/desktop/src/production/tests/deferred.rs", "Picture delivery 1 1 0 2 1 90 70001"],
    ]) {
        const diagnostic = suffix => {
            const d = new NativeDiagnostics(job);
            d.line(row + suffix);
            d.line("thread 'hidden' panicked at " + file + ":20:1:");
            return d.annotations(1)[0];
        };
        assert.match(diagnostic(" vt 1623 540 67000"), /pixels 1623 us, submit 540 us, wait 67000 us/);
        for (const bad of ["", " vt 1100 900 69000", " vt 3 4 5%0A", " vt 4 5 secret", " vt -1 2 3"]) {
            assert.doesNotMatch(diagnostic(bad), /pixels|secret|%/);
        }
    }
});

test("opening work is numeric, bounded and scoped to the relevant trial", () => {
    const scheduled = "apps/desktop/src/production/tests/timed/start.rs";
    const route = "apps/desktop/src/production/tests/rotation/timing.rs";
    const d = new NativeDiagnostics("receivers");
    d.line("Receiver encoder work 25 110 410 1 83 2 pre 2 2 310042");
    d.line("Receiver frame gap 25 1 3 0 3 1 71234");
    d.line("thread 'worker' panicked at " + route + ":38:12:");
    assert.match(d.annotations(1)[0], /opening 2\/2 lanes ready in 310042 us/);
    for (const [job, file] of [["storage", source],["timers",scheduled]]) {
        const check = new NativeDiagnostics(job);
        if (job === "timers") check.line("test production::tests::timed::start::scheduled_recording_starts_while_detached_without_reconnecting ...");
        check.line("Picture delivery 1 2 0 2 1 103 78000 90 134 vt 10000 65000 0 pre 1 2 1400000");
        check.line("Picture delivery 1 2 0 2 1 103 78000 90 134 pre 2 2 39 secret");
        check.line("thread 'worker' panicked at " + file + ":43:7:");
        const annotation=check.annotations(1)[0];
        assert.match(annotation,/skipped 2.*submit 65000 us.*opening 1\/2 lanes ready in 1400000 us/);
        assert.doesNotMatch(annotation,/secret/);
    }
    const bad = new NativeDiagnostics("app");
    bad.line("Picture delivery 1 2 0 2 1 103 78000 90 134 pre 3 2 36");
    assert.doesNotMatch(bad.notices()[0], /opening/);
});

test("a long worker line cannot displace a later panic", () => {
    const d = new NativeDiagnostics("storage");
    const feed = lines(line => d.line(line));
    feed("x".repeat(100000));
    feed("\nOrange check > receiver sync\n");
    feed(`thread 'temporary' panicked at ${source}:45:10:\n`);
    assert.match(d.annotations(101)[0], /receiver sync at .*storage_volume.rs:45/);
});

const movie = { frames: 185, audio: 301, pairs: 7, abs_p95_ms: 20 };
const reserve = {
    version, os: "windows", arch: "x86_64", fault: "reserve", reserve_mib: 2048,
    free_before_mib: 2060, free_under_pressure_mib: 2028, complete_parts: 3,
    parts: 3, retries: 0, wide: movie, tall: movie, resumed: movie,
};
const sync = { ...reserve, fault: "sync", parts: 4, free_under_pressure_mib: 2050 };
const image = { ...reserve, os: "macos", arch: "aarch64", fault: "disk_full",
    free_before_mib: 92, reserve_mib: 32, free_under_pressure_mib: 0 };
const timing = {run:1, cause:"sync", from_part:3, resumed_part:4, failure:null,
    requested_idr:true, keyframe_ms:40, elapsed_ms:80, discarded_video:0, video_interval_ms:40};
const backup = {version, os:"windows", arch:"x86_64", run:1, trigger:"sync", parts:4, sealed:3, timing,
    backup_frames:60, recovered_copy:true, timer_kept:true, redacted:true, retries:0, wide:movie, tall:movie};
function proof(host, results, full = false, backups = [backup]) {
    const d = new NativeDiagnostics(host, host === "storage" ? "aarch64" : "x86_64");
    if (full) d.line("Disposable volume reached ENOSPC at 91373568 bytes of padding");
    for (const result of results) d.line("Storage isolation " + JSON.stringify(result));
    if (host === "windows-storage") {
        for (const row of backups) d.line("Storage backup evidence " + JSON.stringify(row));
    }
    return d.annotations(0);
}

test("require both Windows faults, the tested version, healthy outputs and resumed recording", () => {
    assert.deepEqual(proof("windows-storage", [sync, reserve]), []);
    for (const pair of [[], [reserve], [sync, sync], [reserve, sync, reserve]]) {
        assert.ok(proof("windows-storage", pair).length);
    }
    for (const bad of [{ os: "macos" }, { arch: "aarch64" }, { version: "older" },
        { retries: 1 }, { free_under_pressure_mib: 2048 }, { complete_parts: 1 },
        { resumed: null }, { wide: { ...movie, pairs: 4 } },
        { tall: { ...movie, abs_p95_ms: 100.1 } }]) {
        assert.ok(proof("windows-storage", [{ ...reserve, ...bad }, sync]).length);
    }
});

test("a successful manual restart cannot replace same-run storage recovery", () => {
    const check = rows => proof("windows-storage", [reserve, sync], false, rows);
    for (const rows of [[], [backup, backup], [null]]) assert.ok(check(rows).length);
    for (const bad of [{run:2}, {sealed:4}, {timer_kept:false}, {redacted:false}, {backup_frames:50},
        {trigger:"reserve"}, {recovered_copy:false}, {arch:"aarch64"}, {tall:null}, {wide:{...movie,pairs:1}}]) {
        assert.ok(check([{...backup, ...bad}]).length);
    }
});

test("storage timing must match the actual run, source cadence and audio confirmation", () => {
    for (const bad of [{run:2}, {failure:"write"}, {requested_idr:false}, {from_part:4},
        {resumed_part:null}, {cause:"disk_full"}, {keyframe_ms:81}, {keyframe_ms:"secret"},
        {elapsed_ms:-1}, {video_interval_ms:80}, {discarded_video:1}]) {
        const row = {...backup, timing:{...timing, ...bad}};
        const errors = proof("windows-storage", [reserve, sync], false, [row]);
        assert.equal(errors.length,1);
        assert.doesNotMatch(errors[0],/secret/);
    }
});

test("a Mac image requires ENOSPC and a report, including when the reserve trips first", () => {
    for (const fault of ["reserve", "disk_full"]) {
        assert.deepEqual(proof("storage", [{ ...image, fault }], true), []);
    }
    assert.ok(proof("storage", [image]).length);
    assert.ok(proof("storage", [], true).length);
    assert.ok(proof("storage", [{ ...image, fault: "sync" }], true).length);
    assert.ok(proof("storage", [{ ...image, reserve_mib: 0 }], true).length);
});

test("preserve child status and reject a zero-test storage command", () => {
    const invoke = (name, code) => spawnSync(process.execPath,
        [launcher, name, process.execPath, "-e", code], { encoding: "utf8" });
    const success = invoke("controls", "console.log('ok')");
    assert.equal(success.status, 0);
    assert.equal(success.stdout.trim(), "ok");
    const bad = invoke("receivers",
        `console.error("thread 'sample' panicked at ${source}:27:1:"); process.exitCode=101`);
    assert.equal(bad.status, 101);
    assert.match(bad.stdout, /::error file=.*line=27/);
    const empty = invoke("storage", "console.log('running 0 tests')");
    assert.equal(empty.status, 1);
    assert.match(empty.stdout, /missing ENOSPC evidence/);
});

function playlists(change = () => {}) {
    const d = new NativeDiagnostics("receivers");
    const list = [];
    for (const fps of [25, 30]) {
        const pictures = [false, true, false].map(tall => ({ frames: fps, tall }));
        for (const manual of [false, true]) {
            list.push([manual ? "Operator hold" : "Timed list", {
                fps, background: true, outputs: pictures, manual, same_connections: true,
                releases: manual ? 2 : 0, trigger_delay_ms: 13, private_title: "never publish",
            }]);
        }
        for (const privateAudio of fps === 25 ? [false] : [false, true]) {
            list.push(["Playlist end", {
                version, fps, background: true, recording_sealed: true, reason: "playlist_stop",
                recording_only_audio: privateAudio, stop: 48000,
                outputs: pictures.map(({ frames }) => ({ frames, audio_samples: 48128, silent_peak: 0 })),
            }]);
        }
    }
    for (const fps of [25, 30]) {
        list.push(["Retimed list", {
            fps, background: true, manual: false, same_connections: true,
            releases: 0, retimed: 2, trigger_delay_ms: 11, cuts_48k: [1, 5, 7, 10].map(x => x * 48000),
            outputs: [false, true, false].map(tall => ({
                frames: 11 * fps, tall, spans: [1, 4, 2, 3, 1].map(n => n * fps),
            })),
        }]);
    }
    change(list);
    for (const [name, result] of list) {
        d.line("test module::case ... " + name + " evidence " + JSON.stringify(result));
    }
    return d;
}

test("publish bounded reuse counts only after all receiver trials pass", () => {
    const d = playlists();
    for (let i = 0; i < 5; i++) d.line("Receiver encoder work 30 17 300 -1 280");
    assert.equal(d.notices().length, 1);
    d.line("Receiver encoder work 25 42 301 2 12 43");
    assert.equal(d.notices().length,1);
    d.line("Receiver encoder work 25 42 301 2 12 7");
    assert.match(d.notices()[1], /IDR returns 7/);
    assert.match(d.notices()[1], /Picture reuse 127\/1801 frames, hardware lanes per trial -1\/-1\/-1\/-1\/-1\/2/);
});


test("require each receiver case once and publish only the peak delay", () => {
    const d = playlists();
    assert.deepEqual(d.annotations(0), []);
    assert.deepEqual(d.notices(), [
        "::notice title=Playlist receivers::Nine cases at 25 and 30 fps, peak scheduled delay 13 ms",
    ]);
    for (const change of [
        list => list.pop(),
        list => list.push(list[0]),
        list => { list[1] = list[0]; },
        list => { list[4][1].releases = 1; },
        list => { list[2][1].outputs[2].audio_samples = 47104; },
        list => { list[6][1].outputs[0].silent_peak = 40; },
        list => { list[0][1].trigger_delay_ms = 501; },
        list => { list[7][1].retimed = 1; },
        list => { list[8][1].cuts_48k[1] += 1600; },
        list => { list[7][1].outputs[1].spans[3]--; },
    ]) {
        const bad = playlists(change);
        assert.ok(bad.annotations(0).length);
        assert.deepEqual(bad.notices(), []);
    }
});

test("storage notices include only approved metrics", () => {
    const d = new NativeDiagnostics("windows-storage", "x86_64");
    for (const r of [sync, reserve]) {
        d.line("Storage isolation " + JSON.stringify({ ...r, title: "never publish" }));
    }
    d.line("Storage backup evidence " + JSON.stringify({...backup, path:"never publish"}));
    const notices = d.notices();
    assert.equal(notices.length, 3);
    assert.match(notices[2], /60 backup frames/);
    assert.match(notices[0], /sync, 3\/4 parts sealed, 21 AV pairs/);
    assert.ok(notices.every(line => !line.includes("never publish")));
});

test("only report bounded and consistent loop counters for the corresponding checks", () => {
    const d = new NativeDiagnostics("app");
    const source = "apps/desktop/src/production/tests/deferred.rs";
    const row = "Picture delivery 1 0 0 0 0 500 2100 ";
    d.line(row + "45 123");
    for (const bad of ["54 53","-1 9","5 9999999999","5 50::warning", "private 123"]) d.line(row + bad);
    assert.deepEqual(d.notices(), ["::notice title=Mac app::reused 45/123 pictures"]);
    d.line("thread 'hidden' panicked at " + source + ":40:9:");
    assert.ok(d.annotations(101)[0].endsWith(", reused 45/123 pictures"));
    d.line(row + "-1 -1");
    assert.deepEqual(d.notices(), []);
});

test("snapshot timing follows only the affected check and rejects untrusted data", () => {
    const deferred = "apps/desktop/src/production/tests/deferred.rs";
    for (const [job, path] of [["storage", source], ["windows-storage", source], ["app", deferred]]) {
        const d = new NativeDiagnostics(job);
        d.line("Picture delivery 1 2 0 2 1 1813 61732");
        d.line("Picture delivery 8 0 0 0 0 456 1234%0A::warning");
        d.line("Picture delivery 8 0 0 0 0 456 1234567890");
        d.line("Picture delivery 8 0 0 0 0 private 123");
        d.line("thread 'hidden' panicked at " + path + ":40:9:");
        d.line("thread 'hidden' panicked at " + (path === source ? deferred : source) + ":41:9:");
        const [match, other] = d.annotations(101);
        assert.ok(match.endsWith("parts 1, skipped 2, lagged 0, encoder skips 2, late 1, peak dispatch 1813 us + encode 61732 us"));
        assert.ok(!other.includes("parts "));
        if (job === "app") assert.deepEqual(d.annotations(0), []);
    }
});

function timerGate(change = () => {}) {
    const file = {frames: 125, audio_packets: 235, video_end_ms: 5000, audio_end_ms: 5013};
    const live = {frames: 250, audio_packets: 469, video_end_ms: 10000, audio_end_ms: 10005};
    const pair = {detached:true, connections_preserved:true, streams:[live,live], retries:0, skips:0};
    const media = {frames:200, aac:375, peak:4163, end_gap_ms:0};
    const receipts = [
        ["Recording window evidence", {...pair, local:file, sealed:true, window_ms:6000, delay_ms:24, held_ms:5975}],
        ["Idle recording window", {files:0, expired:true, live_after_expiry:true, received:live}],
        ["Recording deadline evidence", {...pair, local:file, version, elapsed_ms:4006, end_timer_preserved:true}],
        ["Idle recording deadline", {version, files:0, published_after_expiry:true, receiver:live}],
        ["Recording start evidence", {...pair, recording:file, elapsed_ms:3004}],
        ["Scheduled relay evidence", {idle_files:0, local:file, received:live}],
        ["Timer packet evidence", {version, decoded_files:3, elapsed_ms:6003, detached:media, wide:media, tall:media,
            wide_video_matched:200, wide_audio_matched:375, tall_audio_matched:375, note:"private user path"}],
    ];
    change(receipts);
    const d = new NativeDiagnostics("timers");
    const feed = lines(line => d.line(line));
    for (const [name, data] of receipts) {
        feed("test x ... " + name + " ");
        feed(JSON.stringify(data) + "\r\n");
    }
    return d;
}

test("timer receipts require both publishers, scheduled boundaries and complete packet matches", () => {
    const d = timerGate();
    assert.deepEqual(d.annotations(0), []);
    assert.deepEqual(d.notices(), [
        "::notice title=Timer receivers::Seven timer cases, start 3004 ms, stop 4006 ms, window delay 24 ms, session 6003 ms, matched 200 wide frames and 375 AAC packets on each receiver",
    ]);
    for (const breakProof of [
        rows => rows.pop(), rows => rows.push(rows[1]), rows => rows[0][1].held_ms = 4700,
        rows => rows[1][1].files++, rows => rows[2][1].end_timer_preserved = false,
        rows => rows[3][1].receiver.audio_end_ms += 100, rows => rows[4][1].streams.pop(),
        rows => rows[5][1].idle_files++, rows => rows[6][1].tall_audio_matched--,
        rows => rows[6][1].wide_video_matched--, rows => rows[6][1].version = "unknown",
        rows => rows[6][1].elapsed_ms = "6000::warning",
    ]) {
        const bad = timerGate(breakProof);
        assert.deepEqual(bad.notices(), []);
        assert.equal(bad.annotations(0).length, 1);
        assert.doesNotMatch(bad.annotations(0)[0], /warning|private/);
    }
});

test("timer errors retain the affected case and its own bounded track counts", () => {
    const d = new NativeDiagnostics("timers");
    const path = "apps/desktop/src/production/tests/timed/recording.rs";
    d.line("test production::tests::timed::window::recording_window_late_upstream_cannot_reopen_an_expired_run ... Timer track relay 78 146 0 667 -1023");
    d.line("Timer track local 89 122 0 200 3123::error");
    d.line("thread 'private' panicked at " + path + ":42:9:");
    d.line("test production::tests::timed::start::scheduled_recording_starts_while_detached_without_reconnecting ... ");
    d.line("Timer track local 89 122 0 200 1234567890");
    d.line("thread 'private' panicked at " + path + ":42:9:");
    const [first, second] = d.annotations(1);
    assert.ok(first.includes("expired window at " + path + ":42"));
    assert.ok(first.endsWith("relay 78 frames, 146 AAC packets, max cadence error 0/667 us, video minus audio -1023 us"));
    assert.ok(second.endsWith("scheduled start at " + path + ":42 (process exit 1)"));
});
