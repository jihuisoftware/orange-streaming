# Scene timers

Orange Streaming 0.2.121 adds a visible scene countdown and an elapsed-time display. Use a countdown to start a programme after a waiting scene, time a demonstration or coordinate a break. An elapsed timer shows how long the current scene has been running.

## Try a one-minute opener

Choose **添加倒计时暖场** or [import the countdown scene](../assets/templates/DawnCountdown.orange-scene). The editor adds a new copy of [Orange Dawn](layer-motion.md) with the lower caption replaced by a timer. The scene uses all 12 slots. Layer 12 holds the countdown. Its position, size and colours can be edited immediately. The scene itself is silent and makes no requests to stop or switch.

| Landscape with 45 seconds left | Portrait with 5 seconds left |
| --- | --- |
| ![Countdown before warning](evidence/windows-0.2.121-countdown-landscape.png) | ![Countdown with the warning colour](evidence/windows-0.2.121-countdown-portrait.png) |

To add a timer to a different scene, choose **+ 计时器**. Select **画面倒计时** for a countdown or **画面正计时** for elapsed time. The colour, size and timing are shared across canvases. Edit the position, visibility, crop, effects and keyframes independently on each canvas.

- Set a countdown between 1 second and 999 hours, 59 minutes and 59 seconds. The digits change once per second. Durations below an hour use minutes and seconds. Longer countdowns and elapsed time include hours. The elapsed display stops increasing at 999:59:59.
- Set **最后变色** to the remaining seconds at which to use the warning colour. Set it to zero to disable the change. The optional bar shows the remaining fraction. At the end, keep zero visible, hide the whole layer or show one line of up to 32 characters.
- Use **预览最后 5 秒** or **查看归零** to rehearse the ending. The draft timeline also controls [layer motion](layer-motion.md). It leaves the current live programme, media transport and audio untouched. Selecting elapsed mode clears the completion message.

For changes during a show, see [live timer controls](live-timers.md). Pausing a clock preserves its fractional progress. Its linked take or final stop waits until the clock resumes.

## Choose what happens at zero

| Desired outcome | Operator action |
| --- | --- |
| Keep broadcasting the scene | Add the timer only. The completion style controls what stays visible. |
| Switch once | Preload a target from the [independent studio](studio-output.md#安排下一次自动切场) or a [Windows room](room-switching.md). Under **自动切场**, select **计时器 #… 归零**, review and confirm. The worker follows the countdown already on air. If it has ended, the request is rejected. |
| Run a sequence | Select **计时器 #… 归零** as a [playlist hold](studio-output.md#场景轮播). The selected duration must exceed the incoming transition. A timer with a changed duration, an elapsed timer or a countdown disabled on both canvases cannot satisfy the saved condition. |
| End after the final countdown | Use a finite playlist and explicitly approve [ending on the last item](playlist-end.md). A saved playlist never grants consent to stop the programme. |

A timer starts on the first frame of a scene, including the incoming transition. Preloading does not start it. A new take restarts it. The 48 kHz programme clock drives both the rendered digits and the scheduled action. Switching at zero starts the next take at the deadline. A direct cut can therefore leave the previous scene before a zero or final message is visible. Use a longer fixed hold if viewers should see the message.

**Pausing the playlist does not pause the on-screen clock.** Resuming after zero can advance immediately, including a previously approved final stop. Cancel the scheduled stop if the programme should continue. If the next item is still loading or linked narration is playing, an ordinary playlist advance waits for readiness. The control labelled **确认后计时** starts a separate delay when the worker accepts an arrangement. The [session end timer](studio-output.md#本场定时结束) still runs independently.

## Portable format

A timer input can be stored in a scene, a room package or a versioned team scene. Use 0.2.121 or newer on the receiving studio and workers. The message text is part of the scene content. Runtime countdown triggers identify the layer and duration, plus the timer revision after any live edits. They omit message text.

```json
{
  "kind": "timer",
  "timer": {
    "countdown": 60,
    "size": 112,
    "rgb": [255, 255, 255],
    "warning_seconds": 10,
    "warning_rgb": [255, 159, 77],
    "bar": true,
    "finish": { "kind": "message", "text": "即将开始" }
  }
}
```

Set `countdown` to `null` for elapsed time. The other completion styles are `zero` and `hide`. A scheduled take or playlist entry refers to a specific countdown by its layer and seconds. The worker checks this against the approved scene. A timer is only a visual layer. It has no audio routing or capture permissions.

## Reproduce the checks

Run the default suite and the following native tests on Windows with the matching portable package, FFmpeg and ffprobe. The test profile and loopback receivers are disposable.

```powershell
cargo test --locked --workspace
$env:FFMPEG_BIN = (Resolve-Path target/interop/tools/ffmpeg/ffmpeg-9.0.2-essentials_build/bin).Path
$env:ORANGE_TEST_PROGRAM_WORKER = (Resolve-Path target/portable-0.2.168/orange-media-worker.exe).Path
$env:ORANGE_TEST_MEDIA_WORKER = $env:ORANGE_TEST_PROGRAM_WORKER
$env:ORANGE_OUTPUT_TEST_HOME = (New-Item -ItemType Directory -Path (Join-Path $env:TEMP ([guid]::NewGuid()))).FullName
cargo test --locked --workspace --test interop -- timers:: --ignored --test-threads=1 --nocapture
cargo test --locked --workspace --bin orange-streaming -- visible_countdown_can_be_selected_after_it_has_started --ignored --test-threads=1 --nocapture
```

The [native fixture](../apps/media-worker/tests/interop/timers.rs) arms a four-second countdown after the first second. It schedules the following three- and two-second scenes as a playlist. Each countdown includes a 400 ms dissolve. The checker decodes two local receivers and an MP4 at each programme rate. It checks the final frame, the visible progress bar, the warning colour and the blank scene after the first cut. It excludes the incoming dissolves from bar measurements. The [desktop fixture](../apps/desktop/src/production/tests/automatic.rs) clicks through preload, selection, review and confirmation. The default editor test can also export the sample and both example images when `ORANGE_TEST_TIMER_EXAMPLE` points to a new, empty folder.

These tests cover local programme timing. They do not measure remote viewing latency or prove device, platform, installer or macOS acceptance.
