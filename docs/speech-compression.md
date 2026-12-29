# Speech compression

Orange Streaming 0.2.177 adds independent compressors for microphone and presenter speech. Both are off by default. They reduce louder passages before the existing faders and leave the device choices, routing and mute switches alone. A direct external RTMP relay keeps the upstream audio.

## Rehearse

1. In the independent studio, open **调音台 → 人声动态压缩**. Start with the two test tones if a microphone is unavailable. Select **麦克风压缩** and try **麦克风 · 强压**.
2. Compare the recording bus with compression on and off. For this check leave speech ducking, noise reduction and output limiting off. The 440 Hz microphone tone should decrease while the 660 Hz system tone stays at its original level. The [short trial recording](sound-desk.md) captures the recording bus. Disconnect the test sources before starting a programme.
3. For a presenter, choose **角色语音压缩**. Rehearse the actual speech in a local recording. The desk's short audio trial has no live presenter track.
4. Look at the stream, recording and monitor meters. A reduction such as **角色 压缩 −7.4 dB** shows the largest attenuation on that route during the latest block. The source meter still reports its input peak. A meter reading alone does not establish a connection or prove remote playback.

## During a show

- In the independent studio, expand **本场人声压缩** and choose **应用本场压缩**. This changes only the two compressors. **放弃压缩调整** discards the edits. Applying all rehearsal parameters later replaces the live mix, including these settings.
- In a Windows room, use **节目混音 → 人声动态压缩** at setup, or edit the controls during the show and choose **应用混音**. A full-screen presenter retains the **节目原声** fader and send switches. An avatar in a scene uses the separate presenter fader.
- The two compressors are independent. Use the corresponding fader to adjust the final level. Recheck [speech ducking](speech-ducking.md) because the trigger follows the processed speech. Fast transients can still clip. Enable the final output limiter if needed.
- Applying an edit requires a matching mix version. An older worker without the capability does not present the live controls. Connect matching desktop and media worker builds to use the feature.

| Preset | Threshold | Ratio | Attack | Release |
| --- | ---: | ---: | ---: | ---: |
| 轻柔 | −14 dBFS | 2:1 | 18 ms | 220 ms |
| 默认 | −18 dBFS | 3:1 | 10 ms | 180 ms |
| 强压 | −24 dBFS | 5:1 | 4 ms | 140 ms |

Threshold ranges from −40 to −3 dBFS. The ratio ranges from 2:1 to 10:1. Lower the threshold to engage compression earlier or increase the ratio to make loud passages more even. Attack ranges from 1 to 100 ms and release from 40 to 1,200 ms. Increase release if the volume rises too abruptly between words. These times are smoothing constants, so the gain changes gradually.

## Signal path

The [compressor](../crates/program/src/mix/compression.rs) follows a moving peak over ten completed one-millisecond windows. A 6 dB soft knee connects the normal and compressed slopes. Above the knee, a 4:1 ratio turns a 12 dB increase above threshold into 3 dB. Gain smoothing runs per sample. The detector carries incomplete windows across frame boundaries. It adds no audio delay, retains no voice samples and applies no automatic gain boost.

[Each bus](../crates/program/src/mix/routing.rs) owns two separate envelopes. Compression follows microphone noise processing and delay or presenter timing. Faders, the ducking detector, wide summation and the output limiter follow it. Mute or a disabled send clears the affected compressor. Microphone replacement resets its detector. No compressor processes the speech recognition input.

## Windows regression

Use a disposable PowerShell session with the matching portable directory and FFmpeg. These tests use synthetic signals, local loopback and an authenticated monitor feed. The microphone exercise uses the optimized test binary with a synthetic input adapter and the normal capture relay. It does not open a physical microphone.

```powershell
cargo test --locked -p orange-program -p orange-media-worker -p orange-streaming --lib --bins -- mix::compression full_screen_compression compression::tests trial_compresses processing_controls_set_apply
$env:FFMPEG_BIN = (Resolve-Path target/interop/tools/ffmpeg/ffmpeg-9.0.2-essentials_build/bin).Path
$env:ORANGE_TEST_PROGRAM_WORKER = (Resolve-Path target/portable-0.2.178/orange-media-worker.exe).Path
$env:ORANGE_TEST_MEDIA_WORKER = $env:ORANGE_TEST_PROGRAM_WORKER
$env:ORANGE_OUTPUT_TEST_HOME = (New-Item -ItemType Directory -Path (Join-Path $env:TEMP ([guid]::NewGuid().ToString()))).FullName
$env:LOCALAPPDATA = $env:ORANGE_OUTPUT_TEST_HOME
$env:ORANGE_TEST_NATIVE_EVIDENCE = $env:ORANGE_OUTPUT_TEST_HOME
cargo test --locked -p orange-media-worker --test interop -- live_speech_compression_preserves_routes_and_signal_timing --ignored --test-threads=1 --nocapture
cargo test --profile packaging --locked -p orange-media-worker --bin orange-media-worker -- live_microphone_compression_isolated_from_system_recording --ignored --test-threads=1 --nocapture
```

The [presenter test](../apps/media-worker/tests/interop/compression.rs) changes settings on a single tone while decoding two streams and one recording. The [microphone test](../apps/media-worker/src/recording/tests/pressure/inputs.rs) routes the synthetic microphone to both receivers and the system input to the recording. The [unit tests](../crates/program/src/mix/compression/tests.rs) cover the transfer curve, mute fences, independent processing, frame-rate invariance and peak limiting. See [the development log](progress.md) for the observed values.
