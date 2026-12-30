# Audio at recording boundaries

Orange Streaming 0.2.117 finishes the final AAC packets of local programmes on manual shutdown, session timer expiry and [playlist completion](playlist-end.md). Pausing or stopping just the local recorder has a separate path, so publishing can continue while the file closes. These checks cover generated programmes, including scenes, test sources and full-screen presenters. External RTMP input keeps its original packets.

A [recording deadline](recording-timer.md) also uses the independent stop path. It continues counting during a pause or while waiting for input.

## During a show

To put the next chapter into a new file while the recorder keeps running, use [manual split](manual-recording-split.md). The recorder still routes delayed AAC packets by timestamp.

- To close all outputs, use **结束本场** and allow the worker to finish. Wait until the recording is closed before copying or moving it.
- To keep the live stream going, pause or stop the recorder itself. Pausing stops new recording input immediately. During **正在暂停，保存末段** the writer is finishing the current file. The worker reports `paused` only after the writer has sealed it. Resume starts a new file on a usable keyframe. Check the recording state before relying on the new file.
- The recording and stream can use different mixes. Verify the recording column when a source must stay local. The final packets follow the recording's own audio selection.
- A hard process termination, failed encoder, unplugged storage or lost power can still leave incomplete media. Inspect the last part and, where appropriate, save a separate recovery copy.

Use [recording timing checks](recording-timing.md) to inspect a file or compare segments from a finished session. The Windows guide has [operator instructions](../packaging/windows/studio.md#录像尾音与独立停止) and the [storage test notes](endurance.md) cover recovery.

## Why audio can end early

The programme advances by 1,920 samples at 25 fps or 1,600 at 30 fps. AAC uses 1,024-sample access units. At an arbitrary video boundary the encoder can have both a partially filled unit and earlier output still pending. A container can close normally while missing the last part of its audio.

At normal local shutdown the [producer](../apps/media-worker/src/native.rs) supplies padding to the existing encoders and emits only the AAC units covering the programme. This includes the recording-only mix and an independent private branch. No extra video frame or microphone input is acquired. An expired supervised publisher cannot use this path to extend its lease.

For an independent recording cut, the live encoder must keep running. The [recorder](../apps/media-worker/src/recording.rs) accepts the recording mix together with the corresponding native picture on the recording canvas. It retains a bounded, AAC-aligned history of fewer than 13,312 mono samples, less than 278 ms at 48 kHz. This history never enters the RTMP queue or the diagnostic journal.

A pause or stop freezes the history under the same lock that accepts media. The [file writer](../apps/media-worker/src/recording/writer.rs) uses a fresh [AAC encoder](../apps/media-worker/src/encode/tail.rs) to recreate only the pending end of that mix. It checks the AAC format against the file header and discards packets whose timestamps were already submitted. The short history is charged to the writer queue. Normal disk, rollover and failure handling remain in force. A failed writer cannot block the publisher waiting for file I/O. The last AAC packet may include silence up to the next packet boundary.

## Local regression

Use Windows with FFmpeg, FFprobe and a matched portable build. The test uses synthetic tones and temporary directories. The public and private markers are 500 Hz and 1,000 Hz respectively. In private-mix cases a third 1,500 Hz source is routed to the recording only during the pause. The checker rejects this marker in both the recording and the receiver.

```powershell
$env:FFMPEG_BIN = (Resolve-Path -LiteralPath target/interop/tools/ffmpeg/ffmpeg-9.0.2-essentials_build/bin).Path
$env:ORANGE_TEST_PROGRAM_WORKER = (Resolve-Path -LiteralPath target/portable-0.2.182/orange-media-worker.exe).Path
cargo test --workspace --locked --test interop -- routing::boundary::live_pause_stop_restart routing::boundary::recording_only_scene --ignored --test-threads=1 --nocapture
```

The [boundary fixture](../apps/media-worker/tests/interop/boundary.rs) checks three files per streaming run. The first ends on pause, the second on independent recording stop and the third at the end of the show. A single loopback receiver runs continuously. The test checks stale recording controls, journal completion and connection identity. It also closes a recording-only scene and a silent full-screen presenter.

The **Recording boundary evidence** lines give the audio and video end positions in 48 kHz samples. The audio end comes from the final AAC packet timestamp relative to the first video timestamp, plus 1,024 samples. The video end comes from the frame count and programme rate. The checker allows up to two milliseconds of timestamp rounding and one AAC unit of padding. It decodes the audio and checks the frequency content through the final window. These measurements describe local file coverage. They cannot establish platform latency, speech intelligibility or every device's timestamp behaviour.

For a separate simulated writer fault test, use the packaging profile so that an open developer build stays untouched.

```powershell
cargo test --profile packaging --locked -p orange-media-worker --bin orange-media-worker -- live_faults_are_isolated_and_recording_can_resume --ignored --test-threads=1 --nocapture
```

Fault injection is confined to the test binary. The test exercises slow writes, space reservation, partial writes, repeated pauses and recording restart while two independent local receivers keep running. Physical storage failure and long-duration platform playback remain separate acceptance tasks.
