# Start a recording on a countdown

Use **定时开录** to skip a warm-up or record a later segment of a live programme. The media worker keeps one approved start for the current session. This works with a local programme or an external RTMP relay with at least one configured publishing destination. A route can be disconnected or disabled. The countdown does not enable any destination.

To approve a fixed start and finish together, use a [recording window](recording-windows.md). For a relative delay, leave **倒计时** selected.

## Review and arm

1. Start the show in streaming mode, or wait for the previous recording to close. In the independent studio choose **选择目录并设置录像…**. In a Windows room expand **设置并开始本地录制**. Use a matching desktop and media worker.
2. Select a folder and review the container, canvas, segment length, free-space reserve and any rolling retention. Native recording uses an available programme canvas. External relay keeps the original dimensions. The clean view is fixed at launch.
3. Select **定时开录** and set a delay from one second through 999 hours, 59 minutes and 59 seconds. Choose **检查定时开录设置**. The desktop resolves the directory, checks space and writes, flushes and removes a small test file in the background.
4. Confirm within 30 seconds of a successful check. With rolling retention, the confirmation explicitly includes automatic deletion of excess parts. A changed session, previous run, timer revision, delay or recording setting requires another check.
5. Verify the countdown, canvas and file type. The accepted timer continues after the studio detaches or a room controller closes. Use **取消定时开录** before expiry to withdraw it. Cancel before requesting an immediate recording or a different schedule.

## At the deadline

The worker uses elapsed time. It creates no recording or replay buffer during the countdown. At expiry it starts a new local writer. The writer checks the resolved folder and available space again, including at the first eligible keyframe. A missing or redirected folder can fail recording. Review the fault, choose a working folder and try again. Publishing has independent queues.

The deadline starts waiting for valid audio and video headers and a keyframe. An idle external input can remain in this state until the upstream publisher sends them. The first saved frame can therefore be later than the countdown. Check **录像中** and the growing duration before relying on the file. The recording uses the current recording mix and picture, which can include material absent from public output.

Ending the session cancels a pending start. A [recording stop timer](recording-timer.md) belongs to a running recorder and must be set after it starts. The session history and diagnostic export contain countdown events with revisions and elapsed times. A trigger event records admission of the start request. Check recording parts separately for successful writes.

## Reproduce

Run `cargo test --workspace --locked -- scheduled_recording` for timer, folder and review checks. Use the isolated profile, FFmpeg and packaged worker environment in [the recording timer guide](recording-timer.md), then run the live exercises serially.

```sh
cargo test --locked --workspace --bin orange-streaming -- --ignored --nocapture --test-threads=1 scheduled_recording
```

The studio trial starts a portrait recording with the desk detached and decodes the file and both loopback RTMP receivers. The idle relay ends before expiry. The Windows room trial cancels a schedule and records a second run with the same publishing connections.
