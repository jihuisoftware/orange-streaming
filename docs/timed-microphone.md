# Timed programme microphone

Use a timed release for a short introduction, translation or correction during a local production. It is available in the independent studio and Windows room mixer. The microphone can reach every currently enabled send, including a live stream. Start with a recording-only session when learning the controls.

## Make a short contribution

1. Connect a programme microphone. Check the gain and each send in the [sound desk](sound-desk.md). Lock the microphone with **锁定麦克风静音**. Check the worker acknowledgement. The device continues capturing while locked.
2. Choose **解除麦克风静音锁…**. Review the gain and sends. Time choices require a current capture connection, an audible fader and at least one enabled send. They are unavailable during standby, protected voice input, pending changes or with an older worker.
3. Choose **仅解锁 5 秒**, **仅解锁 15 秒**, **仅解锁 30 秒** or **仅解锁 60 秒**. The button submits the request. The separate **确认解除麦克风静音锁** button is an ordinary release without a timer.
4. Check the remaining time in the mixer. To end early, lock the microphone again. The independent studio's **F3** locks both programme inputs. Check the resulting lock state before continuing a private conversation. Closing the desk does not immediately silence the contribution. The deadline remains in the media worker.
5. Review **输入静音锁** in the session history. The start and end are recorded in programme time. A cancellation leaves the microphone locked. A new session uses its own settings.

## What the timer controls

The worker limits the contribution on the 48 kHz programme clock. A second, monotonic deadline prevents a stalled programme from resuming on an expired release. Each block must fit in the sample budget. The last allowed block can end early. The displayed countdown reflects a worker snapshot. Downstream audio already encoded or buffered can still play.

A cover, an applied mix change, an input replacement, a microphone reconnect or a discontinuous programme clock ends the release. The worker checks capture identity again after reading the input. The lock disables microphone sends and discards delayed microphone audio. An independent system lock, microphone gain and the editable send matrix remain unchanged. A [protected voice question](voice-input.md) can still lock both inputs.

### Recovering from an audio interruption

The 0.2.190 worker checks signal continuity even when the same shared capture process stays connected. A producer reset, stale delivery beyond 160 ms, lost samples from a full queue or a short read after playback has started ends a timed release. The mixer checks again after consuming microphone data. It removes the microphone from all three sends before mixing the affected block. Background audio and the system input keep their own settings.

The **信号中断** count refers to interruptions after a complete block has been read. It is separate from device reconnects. Session audio clock summaries include the cumulative count for each input. Zero-valued samples are valid audio. The normal buffer drain on unlock also keeps the current permission. If the signal breaks while a confirmation is open, review the recovered microphone again. Check the lock before continuing a private conversation. A regular untimed release can resume sending automatically once its input is available.

No timer is saved in a room or scene. The command does not open a microphone, enable a new route, change external RTMP audio or authorize team broadcasts. The event log records the programme sample, revision, affected inputs and lock result. The temporary capture identifier stays out of those events.

In the 0.2.191 preview, an established shared reader that overflows resumes from the newest complete block plus its usual reserve. It discards the older backlog once. The desk and local session report include that count in total discarded samples and show its share as **其中恢复时清理**. This preserves headroom for the next packet. The interruption still cancels permission to speak.

## Reproduce the local checks

Use a fresh Windows PowerShell session, a matching desktop and worker, and a local FFmpeg directory. The fixture uses a generated source, two loopback RTMP receivers and an MP4. It does not open a physical device.

```powershell
cargo test --workspace --locked -q -- input_mute:: mixer::mutes::
$env:FFMPEG_BIN = (Resolve-Path 'target/interop/tools/ffmpeg/ffmpeg-9.0.2-essentials_build/bin').Path
$env:ORANGE_TEST_PROGRAM_WORKER = (Resolve-Path 'target/portable-0.2.190/orange-media-worker.exe').Path
$env:ORANGE_TEST_NATIVE_EVIDENCE = (New-Item -ItemType Directory -Path (Join-Path $env:TEMP ([guid]::NewGuid()))).FullName
cargo test --workspace --locked --bin orange-media-worker -- mixer::mutes::tests::timed_microphone_relocks_after_a_stalled_subscriber_without_a_device_reconnect --ignored --exact --nocapture
cargo test --workspace --locked --bin orange-media-worker -- timed_microphone_cuts_both_streams_then_only_the_recording --ignored --test-threads=1 --nocapture
```

The stalled-reader case intentionally stops consuming the synthetic counter until the bounded queue loses samples. It checks the first resumed block and eight following blocks on all three buses. The source stays connected. A new confirmation must succeed and a stale one must fail. At both 25 and 30 fps, exactly one break is expected. The first newly authorized block must still carry only background audio. Fresh microphone audio must then reach all three buses within two seconds. The native check validates both rate reports and publishes only bounded stage and queue diagnostics on failure.

If building locally, use `cargo xtask package-portable` in a fresh target directory and point the test at that build. In the first window, the stream receives the microphone while the recording carries system audio. With the microphone locked, the fixture swaps those routes. The second window sends the microphone only to the recording. A mixer edit ends it early. Peak measurements use 600 ms of decoded PCM starting 200 ms after each mark. They test steady-state routing. End-to-end latency needs separate measurement.
