# Prepare the next operator question

A follow-up can take longer when the [conversation window](answer-history.md) starts dropping older exchanges. With six prior questions the model may need to process most of the input again on question eight. If the presenter normally pauses between questions, try preparing that input during the pause. Leave the option off on a busy machine or when questions arrive back to back.

## Run a local rehearsal

1. Use the independent studio or a Windows room with a live presenter, a local model and direct answers. Start a local recording. Check the speaker's voice and sends first.
2. Open **本机模型问答** or **直播问答**. Enable **本场记忆滚动后自动预备追问**. The setting starts off in every show. Enabling or disabling it resets the two response timing windows. It does not clear the exchanges.
3. Keep the default six turns. The first six direct answers fill the window. When the seventh direct answer finishes, the first exchange drops out and the worker can start preparing the next question. With another limit the first preparation follows the first rollover at that limit.
4. Check **正在预备**, **追问预备完成** or **未完成预备**. Ask whenever you need to. A new request takes priority. The worker stops waiting for unfinished preparation and discards late results. A local inference server may still take time to stop.
5. Compare **提交前预备** with **节目首音**. The first reports a completed preparation for the same model before submission. The second is the usual response time from clicking or releasing the key to the first audible presenter block. The preparation interval is separate. A completed request cannot guarantee that the model will reuse its work.

Each eligible answer can incur **one extra local model request**. The worker uses the same loopback-only model adapter, CPU budget and dispatch accounting as a normal question. This can increase CPU or GPU use and total compute time. Check the programme frame time and audio before using it live.

## Boundaries

- Preparation is offered on local direct-answer shows. It never runs for a selected comment, an independent viewer question, an approved material draft, a scripted line or a team supervisor. A rejected, interrupted or unvoiced turn cannot start preparation.
- The [adapter](../crates/dialogue/src/lib.rs) uses the selected history in order through the last real question. It leaves out the most recent answer during preparation. No unfinished typing or microphone data is sent. The actual follow-up includes the full selected history and the actual answer. Catalogue lookup still runs on the real follow-up. A different set of references can change which input the model can reuse.
- The preparation requests at most one generated token using [Ollama's generation options](https://docs.ollama.com/modelfile#valid-parameters-and-values). The worker discards its contents. It produces no voice, caption, answer receipt or dialogue turn. Preparation times out after 30 seconds. Failure leaves ordinary question submission available.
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
