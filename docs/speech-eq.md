# Shape microphone and presenter tone

Use **人声三段均衡** to adjust the sound of a local microphone, a speaking avatar or both. Each voice has separate controls. Music, clips and system sound keep their own mix. An external RTMP relay uses its upstream audio.

## Rehearse first

1. Open **调音台 → 人声三段均衡** in the independent studio. A Windows room has the same controls in **节目混音**.
2. Enable **麦克风均衡** or **角色语音均衡**. Both start off. Choose a starting point or drag a band between −9 and +9 dB. **平直** resets the three gains. Turning a channel off also clears its settings.
3. Compare at a comfortable monitor level. Cut the strongest problem band first. Boosting several bands can overload the output. Check the output meter and lower the corresponding fader or use the limiter.
4. Without a microphone, try the two test tones. Set only the microphone low band to −9 dB. In a [short recording](sound-desk.md) the 440 Hz tone should decrease slightly while the 660 Hz system tone stays steady. Disconnect the test inputs before starting a show. For the presenter, check a local programme recording with the actual voice.

| Starting point | Low · 160 Hz | Mid · 1,600 Hz | High · 6,400 Hz |
| --- | ---: | ---: | ---: |
| 平直 | 0 | 0 | 0 |
| 清晰 | −4 | +3 | +1 |
| 温暖 | +3 | 0 | −3 |

Each control is a broad bell with Q 0.9. Adjacent bands overlap. The numbers describe gain at each band's centre with the other bands flat.

## Live changes

- In the studio, open **本场人声均衡**. Use **应用本场均衡** for just the two EQ settings, or **放弃均衡调整** to undo pending edits. **应用调音台参数** restores the full rehearsal mix. Applying a new mix version discards unapplied drafts based on an older version.
- In a Windows room choose **应用混音** after reviewing all pending changes. Check the EQ differences before recalling a [mix memory](mix-memories.md). Older workers without EQ support hide live controls. Use matching worker and desktop versions.
- The same settings follow the voice on each selected send. A full-screen presenter uses the programme fader and sends. A presenter in a scene uses the presenter controls. Changing the EQ does not select devices, release mute locks, enable sends or affect voice recognition.
- Signal order runs from [compression](speech-compression.md) through EQ to the fader and [speech ducking](speech-ducking.md). A boost can trigger ducking earlier. The output limiter follows the sum. Each bus keeps its own filter state. A live edit blends the old and new responses over 5 ms at 48 kHz. Muting a voice clears its history immediately.

## Reproduce locally

Use a disposable profile, a matching portable worker and FFmpeg. The ignored test uses a generated three-tone clip and two local RTMP receivers.

```powershell
cargo test --locked -p orange-program -p orange-media-worker -p orange-streaming --lib --bins -- mix::equalizer compression::tests trial_adjusts_the_mic relay::mixer::tests full_screen_compression
$env:FFMPEG_BIN = (Resolve-Path target/interop/tools/ffmpeg/ffmpeg-9.0.2-essentials_build/bin).Path
$env:ORANGE_TEST_PROGRAM_WORKER = (Resolve-Path target/portable-0.2.188-speech-eq/orange-media-worker.exe).Path
$env:ORANGE_OUTPUT_TEST_HOME = (New-Item -ItemType Directory -Path (Join-Path $env:TEMP ([guid]::NewGuid().ToString()))).FullName
$env:LOCALAPPDATA = $env:ORANGE_OUTPUT_TEST_HOME
cargo test --locked -p orange-media-worker --test interop -- voice_backup::compression:: --ignored --nocapture --test-threads=1
```

The [EQ test](../apps/media-worker/tests/interop/equalizer.rs) measures a flat reference, a low boost, a mid cut, a high boost, removal from the recording alone and a return to flat. It checks monitor samples against expected amplitudes, decodes both receiver files and the MP4, and checks packet spacing at 25 and 30 fps. The [mixer tests](../crates/program/src/mix/equalizer/tests.rs) cover level limits, old profiles, filter changes, routing and mute boundaries. These checks do not measure physical microphones, acoustic feedback or platform playback.
