# Adjust an automatic scene countdown

Use **确认后计时** for a handoff that may move during a live show. The presenter can finish a demonstration while the next shot stays prepared. This works in the independent studio and Windows local rooms. Use a matching desktop and media worker.

1. Start a local scene programme. Prepare the next shot in preview. Choose **预载预览素材**, select **确认后计时** and enter a duration, for example 10 seconds. Review the scene and transition, then confirm. Target devices may start capturing immediately.
2. Choose **暂停切场倒计时** before zero. Check for **切场倒计时已暂停** and the remaining time. The current programme, all destinations and the recording continue. The worker keeps the approved target and any prepared inputs open.
3. Choose **延长 10 秒** to add time, or **重置为 10 秒** to restore the duration you originally approved. The reset label follows that duration. Both preserve the current running or paused state. Resetting a running timer can bring the cut closer.
4. Choose **继续切场倒计时** to resume from the remaining time. The worker counts 48 kHz programme samples and starts the transition on the first eligible frame. A pause survives closing and reopening the controls while the worker keeps running.
5. Choose **立即切入已安排场景** for an immediate take even while paused. **取消自动切场** releases the target. Standby cancels the arrangement. Leaving standby cannot restart it.

## Timing and review

The worker rejects commands for an older revision, an expired delay or a different standby state. When another operator acts first, check the new status before trying again. A request that reaches the worker after a cut cannot undo it. Editing the preview cannot replace an approved shot.

Open the session history under **自动切场** for the action, remaining time at the edit and programme timestamps. The initial duration identifies the original arrangement. The session end timer runs independently. Use the source controls for a [visible countdown](scene-timers.md), media or a slideshow. [Fixed-time takes](clock-takes.md) keep their selected wall time.

## Reproduce

Use a new output directory and set `ORANGE_TEST_MEDIA_WORKER` to the packaged worker. For the two receiver trials set `FFMPEG_BIN` to a directory containing FFmpeg and FFprobe. The Windows room test also needs `LOCALAPPDATA` set to the same disposable directory as `ORANGE_OUTPUT_TEST_HOME` in the test shell.

```sh
cargo test --workspace --locked -- automation::
cargo test --workspace --locked --bin orange-streaming -- --ignored --test-threads=1 --nocapture frozen_delay_survives_detach_and_resumes_on_both_canvases room_delay_edits_survive_reopen_and_require_a_current_revision
```

The independent studio trial decodes both RTMP receivers and the MP4 at 25 and 30 fps. The room trial reopens the controls with a different preview and checks an immediate take from a paused state. Both use temporary local sessions.
