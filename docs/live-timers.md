# Live timer controls

Orange Streaming 0.2.122 lets the presenter hold or adjust an individual [on-screen timer](scene-timers.md) during a show. Use it to extend a break, freeze a quiz clock or correct an elapsed reading. The controller edits the current appearance of the scene. It never writes those readings to the saved scene, a playlist or a room package.

## During a show

1. In the independent studio or a Windows room, take a local scene with one or more timer layers. Start with **添加倒计时暖场** to try the controls in a recording-only session. The **播出画面计时器** panel lists the timer layers of the live scene by layer number. It is separate from draft rehearsal.
2. Select **暂停计时** on the intended row. Wait for the worker to confirm the frame. Both canvases stop counting at the same position. The audio, camera, [layer motion](layer-motion.md), recordings and other clocks keep moving.
3. Select **继续计时** to resume with the fractional part of the second preserved. The worker times the operation by programme samples. The number on the desktop can lag the output by a status refresh.
4. For an unlinked clock, choose **调整读数…**. A countdown accepts the remaining seconds from 1 to the configured total. For an elapsed clock, enter the time already used, from 0 to 999:59:58. Confirm the displayed time. **重置…** restores the initial reading. Either operation preserves a pause. To hold for longer than the configured countdown, pause before reaching zero.
5. Check the programme monitor. Transferring the same live session into the background and reopening its controller preserves the reading, pause and link. Taking a new scene starts fresh clocks, even when returning to a previous scene. A queued operation for an old visit cannot change them.

The controls apply to locally operated scene programmes. Preview, external RTMP relay, full-screen actor output and supervised node jobs do not accept these edits.

## When the timer triggers another action

| Condition | Effect of pausing the timer |
| --- | --- |
| No link | The individual display freezes. Restart and adjustment remain available. |
| Approved automatic take | The take waits for the remaining time after resume. The operator can still cancel the plan or explicitly take early. |
| Playlist advance | The clock stops progressing toward the next item. Pausing or resuming the playlist itself is a separate operation. |
| Approved playlist end | Automatic shutdown waits for the timer to resume and reach zero. The independent session end timer still runs. Use **取消自动下播** if you want to keep broadcasting. |

Linked timers require confirmation to pause or resume. To set a different reading, cancel the linked action or stop the playlist first. Adjust the clock and approve the intended action again. The one-shot scheduler can also be attached to a clock already paused. A change between review and confirmation invalidates the review.

Entering standby prevents new edits and can cancel a pending one. A pause that has already taken effect persists on the same scene. The ordinary safety rules for cancelling automation on standby still apply. During staged publication an edit invalidates a previous request to enable destinations. Review the routes again.

## Timing and history

The worker retains the elapsed sample and the position at which it was frozen or restarted. Both compositors evaluate that position relative to the incoming scene's first frame. The previous scene keeps its own clock during a dissolve. A pause does not freeze the 48 kHz programme clock. For example, a countdown with 1.75 seconds remaining when paused waits exactly those 84,000 samples after resume, subject to frame boundaries and normal readiness checks.

Each edit is bound to the authenticated session, scene version, standby revision, timer revision and current link. A newer edit or a changed link prevents replay. Accepted actions are checked again at the frame boundary before evaluating the automatic take or playlist deadline. Look for **画面计时器** in the history. A diagnostic event records the operation, layer, link, revision, reading, frame time and whether it took effect. Completion messages, scene names and local paths are omitted.

## Reproduce the local checks

Use the matching portable build and FFmpeg tools on Windows. Use a fresh profile directory for each desktop run. The fixtures generate their own scenes, media, recording directories and local receivers.

```powershell
cargo test --workspace --locked
$env:FFMPEG_BIN = (Resolve-Path target/interop/tools/ffmpeg/ffmpeg-9.0.2-essentials_build/bin).Path
$env:ORANGE_TEST_PROGRAM_WORKER = (Resolve-Path target/portable-0.2.152/orange-media-worker.exe).Path
$env:ORANGE_TEST_MEDIA_WORKER = $env:ORANGE_TEST_PROGRAM_WORKER
$env:ORANGE_OUTPUT_TEST_HOME = (New-Item -ItemType Directory -Path (Join-Path $env:TEMP ([guid]::NewGuid()))).FullName
cargo test --workspace --locked --test interop -- timers::live:: --ignored --test-threads=1 --nocapture
cargo test --workspace --locked --bin orange-streaming -- live_timer_panel_survives_reattachment_and_resumes_a_frozen_take --ignored --test-threads=1 --nocapture
```

The [native fixture](../apps/media-worker/tests/interop/timers_live.rs) measures the visible countdown bar in decoded landscape and portrait loopbacks and an MP4 at both 25 and 30 fps. It also checks an independent count-up clock, retries, changed plans, the automatic cut, final shutdown and classic room recording. The [desktop fixture](../apps/desktop/src/production/tests/automatic.rs) uses the real control buttons, leaves the programme running, reopens it, cancels a review and resumes a linked take. These checks do not establish performance on physical capture devices or public platforms.
