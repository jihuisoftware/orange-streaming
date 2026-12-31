# How many prior answers to include

During a local presenter show, expand **本机模型问答** in the independent studio or **直播问答** in a Windows room. In **连续问答 · 最多参考**, choose a number from one to six. The selected number comes from the running worker. A new show starts at six. Older workers do not offer this control.

Try a smaller number when [first-clause generation](question-timing.md) dominates the wait for a short direct answer. For a demonstration with several products, choose enough history to keep the product or variant in scope. A shorter prompt can lose references to earlier topics. It cannot guarantee that a particular model will respond faster.

With time between questions you can also [prepare a rolling conversation](answer-preparation.md) while retaining all six exchanges. Preparation is optional and uses additional local inference.

## What changes

- The worker retains up to six exchanges in this show. The control changes how many of the newest exchanges it supplies to the local model **and** to follow-up catalogue lookup. It preserves their original order. An interrupted reply contributes only completed clauses with an interruption marker.
- Check **下次参考最近** for the number available to the next continuous question. **本场保留** gives the number still stored. Raising the limit can bring an older exchange back into scope. To forget the retained exchanges, use **清空对话记忆** in the studio. Clearing does not change the selected limit. Ending the session drops the history and setting.
- The setting applies to manual text and automatic voice questions. It leaves the current question, persona, approved facts and review policy unchanged. A [selected comment](answer-sources.md), an independent viewer question and a [guided answer](guided-answers.md) cannot inherit operator history. Do not use a one-turn window as a privacy boundary.
- Finish or discard a pending answer before changing the window. A stale control, active turn or unconfirmed interruption blocks the change. New clients bind a typed request to the selected settings. The existing speech revision invalidates a pending automatic transcription after an edit.
- Changing the limit clears both timing windows. A repeated selection has no effect. The answer row shows how many exchanges the worker included. An independent question shows zero. Time spent waiting for approval remains separate from direct-answer percentiles.

## Measure locally

Use the [Windows recording setup](question-timing.md#reproduce-the-windows-recording-trial) with the matching worker and a fresh output directory. The comparison uses the same presenter, the same 30 distinct short Chinese prompts in the same order and one independent reviewed turn per setting. It records separate sessions for six and two. Run without other model requests or builds. Warm-up, backend caching, thread budget and trial order can all affect results.

```powershell
cargo test --workspace --locked --bin orange-streaming -- --ignored --exact --nocapture production::tests::host::typed::compare_operator_history_windows
foreach ($limit in 6, 2) {
  node tools/test-support/question-timing.mjs (Join-Path $env:ORANGE_OUTPUT_TEST_HOME "context-$limit/timings.json")
}
```

The [comparison](../apps/desktop/src/production/tests/host/typed.rs) checks the included count on each turn, rejects stale requests and edits during review, verifies the return to six exchanges, checks the measured sample against decoded recording audio and verifies memory clearing. The [conversation trial](../apps/desktop/src/production/tests/host.rs) checks a real product follow-up and an isolated viewer question. Use a separate directory for each test process. The paired text runs cannot establish the warmed microphone P95 target or remote viewer latency.
