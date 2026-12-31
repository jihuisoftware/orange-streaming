# Prepare the next operator question

A follow-up can take longer when the [conversation window](answer-history.md) starts dropping older exchanges. With six prior questions the model may need to process most of the input again on question eight. If the presenter normally pauses between questions, try preparing that input during the pause. Leave the option off on a busy machine or when questions arrive back to back.

## Run a local rehearsal

1. Use the independent studio or a Windows room with a live presenter, a local model and direct answers. Start a local recording. Check the speaker's voice and sends first.
2. Open **本机模型问答** or **直播问答**. Enable **本场记忆滚动后自动预备追问**. The setting starts off in every show. Enabling or disabling it resets the two response timing windows. It does not clear the exchanges.
3. Keep the default six turns. The first six direct answers fill the window. When the seventh direct answer finishes, the first exchange drops out and the worker can start preparing the next question. With another limit the first preparation follows the first rollover at that limit.
4. Check **正在预备**, **追问预备完成** or **未完成预备**. Ask whenever you need to. A new request takes priority. The worker stops waiting for unfinished preparation and discards late results. A local inference server may still take time to stop.
5. Compare **提交前预备** with **节目首音**. The first reports a completed preparation for the same model before submission. The second is the usual response time from clicking or releasing the key to the first audible presenter block. The preparation interval and the initial waiting period are separate. A completed request cannot guarantee that the model will reuse its work.

## Leave room for a quick question

In **回答后等待**, choose immediate preparation or wait 1.5, 3 or 5 seconds. A new show defaults to 1.5 seconds when enabled. The delay begins after a qualifying answer finishes. Changing it clears the text and speech timing windows and retires any pending preparation. This leaves the six stored exchanges intact. Switching off and back on within that show remembers the delay. An older media worker that lacks the selector can still start work immediately.

During the countdown, a newly submitted question, an ordinary interruption or a successful protected microphone hold retires the pending job. A held microphone with **仅下次提问保留节目输入** and no interruption may bypass the protection request. In that case use **跳过本次预备** if you need the model immediately. Editing text alone does not submit a question.

- **跳过本次预备** skips one pending preparation. The next eligible answer can still start another. An old click cannot cancel a newer preparation.
- **停止本次预备** stops waiting for an already dispatched request. The model may continue working briefly. A job that already completed is left available for a matching follow-up.
- **调用前跳过** counts work retired before the model adapter accepted it. **已发起** counts adapter attempts, including attempts that may fail local model validation. **中途取消** counts retired in-flight attempts. These are per-show counters, not an invoice. **完成** does not guarantee cache reuse.

The [worker](../apps/media-worker/src/live_voice/preparation.rs) checks the monotonic deadline on the normal programme path. A lost output or disconnected presenter during the countdown can retire the work. No wait runs on the audio thread. The next eligible tick hands the request to the existing model lane. The waiting time is outside `preparation_ms` and the submission-to-audio timer. Compare the full rehearsal duration too.

Each eligible answer can incur **one extra local model request**. The worker uses the same loopback-only model adapter, CPU budget and dispatch accounting as a normal question. This can increase CPU or GPU use and total compute time. Check the programme frame time and audio before using it live.

## Boundaries

- Preparation is offered on local direct-answer shows. It never runs for a selected comment, an independent viewer question, an approved material draft, a scripted line or a team supervisor. A rejected, interrupted or unvoiced turn cannot start preparation.
- The [adapter](../crates/dialogue/src/lib.rs) uses the selected history in order through the last real question. It leaves out the most recent answer during preparation. No unfinished typing or microphone data is sent. The actual follow-up includes the full selected history and the actual answer. Catalogue lookup still runs on the real follow-up. A different set of references can change which input the model can reuse.
- The preparation requests at most one generated token using [Ollama's generation options](https://docs.ollama.com/modelfile#valid-parameters-and-values). The worker discards its contents. It produces no voice, caption, answer receipt or dialogue turn. Once started, preparation times out after 30 seconds. Failure leaves ordinary question submission available.
- Switching the reference limit, clearing the conversation or ending the show disables preparation. With the same limit, a new question or an interruption retires any outstanding result. Clearing the local conversation does not control caching inside the inference service.

## Verify with the packaged worker

Follow the [recording setup](question-timing.md#reproduce-the-windows-recording-trial) in a fresh directory. The trial runs the same 30 distinct short questions twice, first normally, then with preparation enabled. It waits for preparation before questions eight through thirty. The last background request is interrupted by an independent reviewed question. This measures a show with idle gaps. It cannot predict the performance of a continuous queue.

```powershell
cargo test --workspace --locked --bin orange-streaming -- --ignored --exact --nocapture production::tests::host::typed::prepare_six_turn_followups
foreach ($name in 'context-6', 'prepared-6') {
    node tools/test-support/question-timing.mjs (Join-Path $env:ORANGE_OUTPUT_TEST_HOME "$name/timings.json")
}
```

The [test](../apps/desktop/src/production/tests/host/typed.rs) checks generation numbers, exact context length, decoded sound near every measured onset and silence inside the measured preparation gaps. The report includes elapsed time for each full series. The analyser gives preparation durations separately. Its `sequential_p95_ms` adds the completed preparation and response durations **within each turn** before ranking them. This estimates the cost of waiting for both stages in succession. It excludes time between stages and cannot measure platform playback.

## Verify a mixed sequence

Use another fresh output directory and the same model and worker setup. The [mixed trial](../apps/desktop/src/production/tests/host/typed.rs) keeps all six turns and 30 distinct direct questions. After rollover it alternates immediate questions, operator skips, idle preparation and a protected input reservation without opening a microphone. The final independent reviewed question also arrives inside the delay.

```powershell
cargo test --workspace --locked --bin orange-streaming -- --ignored --exact --nocapture production::tests::host::typed::rapid_followups_yield_before_local_model_dispatch
$dir = Join-Path $env:ORANGE_OUTPUT_TEST_HOME 'mixed-6'
node tools/test-support/question-timing.mjs (Join-Path $dir 'timings.json') (Join-Path $dir 'report.json')
```

Expect six completed preparations and 18 skips before dispatch, with no in-flight cancellation. Check all 31 recorded replies, six silent intervals and the rejection of stale skip requests. The timing tool checks packet evidence from the trial and keeps the final review separate from direct samples.
