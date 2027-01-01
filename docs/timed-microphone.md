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

In the 0.2.191 beta, an established shared reader that overflows resumes from the newest complete block plus its usual reserve. It discards the older backlog once. The desk and local session report include that count in total discarded samples and show its share as **其中恢复时清理**. This preserves headroom for the next packet. The interruption still cancels permission to speak.

## Check the packaged microphone lock

Open **独立场景制作** and choose **麦克风静音保护自检** in the top toolbar. The check starts a separate media worker with a synthetic 48 kHz counter. It needs no recording directory, device permission, open room or platform connection. The private test mixer never plays its samples on a speaker. Wait for both rows and choose **保存音频报告** to keep a local JSON report.

1. At 25 and 30 fps, a temporary release admits the counter on the stream, recording and monitor buses. The test pauses the reader until the queue actually overflows. A discarded sample count is expected in this test.
2. The first block after loss must relock at the exact programme sample. Every sample on all three buses must match the background for nine consecutive blocks. A stale release must fail on the same connection.
3. After renewed approval the first block must still contain only background audio. The counter must then return on all three buses within two seconds. Both checks must release their sources. A second signal break, gap or reconnect fails the check.

If a row stops early, keep the real microphone locked. The row identifies the last stage reached and the number of protected blocks. Check the worker version and machine load, then repeat in an idle studio. This test cannot verify hardware mute buttons, real device permissions, acoustic echo or viewer playback.

Hover over a result for missing blocks, buffer waits, timeouts, peak scheduling lateness and the longest delivery interval. The JSON report uses `space_waits`, `space_timeouts`, `max_late_us` and `max_delivery_gap_us`. Times are in microseconds. The `priming` stage begins after the first silent block confirms a release. A failure here means the test was waiting for fresh counter audio. Each rate uses the live programme timer. The intentional pause ends with a new cadence, so expired ticks do not consume a burst of samples. The report includes the final input counters even if the test stops between phases.

### Read the nine protected blocks

The 0.2.192 microphone check runs on the [same current-thread runtime](../apps/media-worker/src/native.rs) as the scene mixer, with the I/O driver and timers enabled. Both use the programme interval with skipped missed ticks. The separate Mac test process holds the same latency-sensitive activity as the packaged worker for the duration of the trial. The producer keeps its own clock. No timer, queue or output threshold is relaxed for the test.

Hover over a result to see the longest time between protected reads and the first block at which an additional break was observed. In the saved report, `breaks_at_block` contains nine cumulative counts, starting with the first read after the intentional stall. Every count must be one. `protected_gaps_us` contains the eight wall-clock intervals between those read starts in microseconds. A zero means the interval was not observed. The intentional stall itself is outside those eight intervals. A partial trace cannot pass. Keep the desktop and worker from the same package together.

Compare these intervals with `max_late_us` (worst programme tick lateness over the trial) and `max_delivery_gap_us` (longest observed wait for a packet). A long read interval alone does not identify which component caused a loss. A new interruption still requires explicit authorization before voice can return.

### How the reader handles a burst after release

The mixer clears the old speech queue at the unlock boundary. If a fresh continuous packet would overflow the 7,680-sample ring by at most 1,920 samples, the subscriber can wait up to 60 ms. The original 160 ms age limit still applies. The producer, other subscribers and the mixer continue independently.

When the ring has more than 1,920 free places, holding the entire packet can leave too little audio to start. The [subscriber](../crates/capture/src/audio/relay.rs) now makes the part that fits readable immediately and keeps just the remainder in flight. With 5,280 samples ready on a 30 fps Mac, the first block needs 5,440 samples including its reserve. If the next 2,880 samples arrive together, 2,400 go straight into the ring. The remaining 480 can enter after the mixer reads. At most one packet is outstanding. A second read can help only within the original deadline.

At 25 fps the shared Mac reader now keeps the same 80 ms reserve as at 30 fps. This adds 20 ms of buffered audio at 25 fps and can delay the first complete read by one tick. Direct inputs and Windows keep their previous settings. A [synthetic replay](../crates/capture/src/audio/recenter.rs) places a 97,055 µs delivery interval across two reads after an overflow. Both blocks must contain the exact original samples. If delivery then stops, the next short block must still register a break. The [native report](https://github.com/jihuisoftware/orange-streaming/actions/runs/53046902345/job/164267801263) provides the maximum interval but cannot establish its ordering relative to each read.

**分批接收** counts these split deliveries. **先入队** counts samples made available before the wait. Neither is a loss counter. Check gaps, discarded samples and signal breaks separately. The [boundary tests](../crates/capture/src/audio/relay/split.rs) cover both frame rates, both platform reserves, the active and rearming paths, real wire framing on two in-memory connections, expiration and a second flush.

A second clear removes all unread samples, including the pending suffix. An input reset, missed samples, an excessive burst or an actual timeout with loss still interrupts the release. The [deterministic check](../crates/capture/src/audio/relay/rearm.rs) starts with a 106 ms residual queue at 30 fps, clears it and supplies 7,200 new samples followed by 960. It verifies all 8,160 fresh samples in order, excludes pre-release samples and tests both host reserves at both rates.

Run the same check from a packaged Windows directory with `orange-streaming.exe --check-microphone NEW_REPORT.json`. On macOS use `"Orange Streaming.app/Contents/MacOS/orange-streaming" --check-microphone NEW_REPORT.json`. Supply a new filename. A failure returns a nonzero exit code. When a report can be saved it includes a fixed error message and any compatible counters. Neither raw audio nor the private test token is exported. The separate `--check-audio` test still checks uninterrupted programme audio while the preview is stalled.

## Reproduce the local checks

Use a fresh Windows PowerShell session, a matching desktop and worker, and a local FFmpeg directory. The fixture uses a generated source, two loopback RTMP receivers and an MP4. It does not open a physical device.

```powershell
cargo test --workspace --locked -q -- input_mute:: mixer::mutes:: native::programme_runtime_drives_io_and_audio_ticks_together
$env:FFMPEG_BIN = (Resolve-Path 'target/interop/tools/ffmpeg/ffmpeg-9.0.2-essentials_build/bin').Path
$env:ORANGE_TEST_PROGRAM_WORKER = (Resolve-Path 'target/portable-0.2.192/orange-media-worker.exe').Path
$env:ORANGE_TEST_NATIVE_EVIDENCE = (New-Item -ItemType Directory -Path (Join-Path $env:TEMP ([guid]::NewGuid()))).FullName
cargo test --workspace --locked --bin orange-media-worker -- mixer::mutes::tests::timed_microphone_relocks_after_a_stalled_subscriber_without_a_device_reconnect --ignored --exact --nocapture
cargo test --workspace --locked --bin orange-media-worker -- timed_microphone_cuts_both_streams_then_only_the_recording --ignored --test-threads=1 --nocapture
```

The stalled-reader case intentionally stops consuming the synthetic counter until the bounded queue loses samples. It checks the first resumed block and eight following blocks on all three buses. The source stays connected. A new confirmation must succeed and a stale one must fail. At both 25 and 30 fps, exactly one break is expected. The first newly authorized block must still carry only background audio. Fresh microphone audio must then reach all three buses within two seconds. The native check validates both rate reports and publishes only bounded stage and queue diagnostics on failure.

If building locally, use `cargo xtask package-portable` in a fresh target directory and point the test at that build. In the first window, the stream receives the microphone while the recording carries system audio. With the microphone locked, the fixture swaps those routes. The second window sends the microphone only to the recording. A mixer edit ends it early. Peak measurements use 600 ms of decoded PCM starting 200 ms after each mark. They test steady-state routing. End-to-end latency needs separate measurement.
