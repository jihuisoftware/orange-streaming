# Silence warnings for live mixes

A working video connection can carry silent audio. The independent studio and Windows room console can watch the stream and recording mixes separately during a local show. Use this with scenes, test sources or a full-screen presenter. No camera, microphone, model or speaker is required.

## Operator workflow

1. Begin a show and expand **无声提醒**. Select 3, 5, 10 or 30 seconds for each mix you expect to hear. Both start off for each session. Choosing **关闭** on one mix leaves the other unchanged.
2. When a warning appears, check the source, fader and send switches for that column. Check the corresponding playback or recording separately. The independent studio also flags unacknowledged incidents in its output summary.
3. **知道了** acknowledges only the current incident on the named mix. It changes no gain, route, capture permission or device. A sustained return of sound automatically rearms the next warning. A later silence has a new incident number.
4. A detached desk does not need to poll the mixer to keep the timers running. Reopen the show to see the current state. After the show, inspect **无声提醒** in session history or the structured `silence_watch` events in a diagnostic export. No PCM, device names, addresses or stream keys are included in these events.

## What counts

The [worker](../apps/media-worker/src/mixer/silence.rs) uses the final 16-bit output peak after routing, gain and limiting, once per programme block. A block is quiet when its absolute peak is at most 32, approximately −60 dBFS. A warning opens after the full selected interval of consecutive quiet blocks. Once open, it remains unresolved through brief clicks. It takes 9,600 consecutive samples in above-threshold blocks to recover, or 200 ms on the 48 kHz programme clock. Acknowledging an incident does not reset that clock.

| Condition | Effect |
| --- | --- |
| At least one destination is sending | The public mix is eligible. Multiple destinations share one timer. |
| The recorder is writing | The recording mix is eligible. Pause, stop or a changed recording epoch breaks the interval. |
| Full programme mute or standby | Both timers suspend. Source mutes and disabled sends remain observable. |
| A discontinuity in programme samples | The previous interval ends. Unrelated blocks cannot accumulate toward one warning. |
| Settings change during an incident | The incident closes as a settings change. The new threshold starts with the next eligible block. |

The [event format](../crates/program/src/mix/silence.rs) distinguishes opening, acknowledgement, recovery, interruption and settings changes. An interruption does not prove sound returned. A show can end with an unresolved incident. This feature measures the local mix before encoding. It cannot detect a silent player downstream, a failed speaker, a missing track after encoding or an individual quiet input masked by another sound. The local listening mix has no effect on either timer. External RTMP passthrough and remote team sessions do not expose these controls.

## Local checks

Use a dedicated PowerShell session with matching Windows portable workers and FFmpeg. All receiver traffic stays on loopback.

```powershell
cargo test --locked --workspace -- silence::
$env:FFMPEG_BIN = (Resolve-Path target/interop/tools/ffmpeg/ffmpeg-9.0.2-essentials_build/bin).Path
$env:ORANGE_TEST_MEDIA_WORKER = (Resolve-Path target/portable-0.2.179-audio-watch/orange-media-worker.exe).Path
$env:ORANGE_OUTPUT_TEST_HOME = (New-Item -ItemType Directory -Path (Join-Path $env:TEMP ([guid]::NewGuid().ToString()))).FullName
$env:LOCALAPPDATA = $env:ORANGE_OUTPUT_TEST_HOME
cargo test --locked --workspace --bin orange-streaming -- sustained_silence_is_scoped_to_each_bus room_silence_watch_ignores_a_paused_recorder --ignored --test-threads=1 --nocapture
```

The [studio regression](../apps/desktop/src/production/tests/media_fade/silence.rs) uses a synthetic tone and changes the two send columns during dual-canvas streaming and MP4 recording. It checks events against the applied sample positions at both 25 and 30 fps. FFmpeg independently decodes each receiver file and the recording. The [room test](../apps/desktop/src/relay/mixer.rs) pauses and resumes recording while streaming, checks acknowledgement handling and enters emergency cover. These tests do not verify physical capture, platform accounts or long-duration operation.
