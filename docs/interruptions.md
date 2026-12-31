# Presenter interruption timing

In the independent studio or a Windows room, start a local programme with a speaking presenter. Choose **打断并暂停** while the presenter is talking. A press-to-talk question can also request an interruption. Wait for the local stop acknowledgement. To speak on air yourself, use [human takeover](host-return.md) and check the microphone sends.

## Reading the result

- **本机停声** measures time from the worker receiving a stop to submitting a block without the old speech to at least one local output. It includes the wait for the next programme block. Buffered playback can continue downstream.
- The panel shows P50 and P95 for up to 30 recent operator interruptions with audio in the previous role block. The nearest-rank P95 target is 250 ms. Fewer than 20 observations are marked as a small sample. A warning colour indicates that P95 exceeds the target.
- A cancellation before speech begins stays out of the voiced sample. Standby, human takeover and [team withdrawals](team-withdrawals.md) use separate checks. Reopening the controls in the same running programme retains the recent measurements. A new programme starts empty.
- Review **角色停声** in session history for individual samples. The rolling calculation uses timings only. It contains no draft, transcript, command text or device identifier.

A normal interrupt may smooth the last role sample for up to 144 samples at 48 kHz. A hard stop wins over a pending fade. Repeated stops for the same pending cancellation retain the original clock. The worker can prepare a new operator line immediately, but its audio and captions wait until the previous stop is submitted. With no accepted output the stop stays pending. The next attempt never replays the fade. The microphone and programme sources keep their existing routing.

## Reproduce

Run the following cases in separate processes from the workspace root. The first uses generated PCM and initializes a process-wide monitor. The Windows receiver trials require a matching packaged media worker and avatar worker, a local Mandarin system voice and FFmpeg. Use an empty evidence directory and keep the workers together.

```powershell
cargo test --workspace --locked --bin orange-media-worker -- --ignored --exact live_voice::tests::queued_operator_line_and_team_takeover_preserve_the_stop_boundary
$env:ORANGE_TEST_PROGRAM_WORKER = (Resolve-Path target/portable-0.2.191/orange-media-worker.exe).Path
$env:FFMPEG_BIN = (Resolve-Path target/interop/tools/ffmpeg/ffmpeg-9.0.2-essentials_build/bin).Path
$env:ORANGE_TEST_NATIVE_EVIDENCE = (New-Item -ItemType Directory -Path (Join-Path $env:TEMP ([guid]::NewGuid()))).FullName
cargo test --workspace --locked --test interop -- --ignored --test-threads=1 --nocapture routing::interrupt:: host::handoff::mixed_speech_thirty_takeovers_across_dual_outputs_and_recording
```

The receiver trials use synthesized Mandarin, two generated background tones and loopback outputs. They do not open a microphone, contact a model service or publish to an external platform. Check real microphone pickup and audience playback separately.
