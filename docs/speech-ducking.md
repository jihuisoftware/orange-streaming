# Speech ducking

Orange Streaming 0.2.126 can lower a background source while a person or a virtual presenter speaks. This works in local scene programmes with a microphone alone, a presenter alone or both. The [independent desk](sound-desk.md) and the Windows room mixer share the same controls. An external RTMP relay retains the original audio.

[Speech compression](speech-compression.md) affects the signal that reaches the detector. Recheck the trigger meter after changing either compressor or fader.

For a manual change across scenes, use [live media fades](live-media-fades.md). Automatic speech ducking can reduce the level further.

## Choose a mix

1. Open **调音台** in the independent studio or **节目混音** in a Windows scene room. Enable **讲话时自动压低背景音**. It starts off. The switch leaves device selection, mute and send controls unchanged.
2. Choose **麦克风或角色** for either speaker, **仅麦克风** for the microphone or **仅角色语音** for the presenter. For a host speaking over a remote guest, keep the guest on a separate system input and choose **素材与测试音** as the target. For a demonstration with loud application audio, choose **仅系统声音** or **素材和系统声音**. System audio may also contain guests and notifications.
3. Watch **触发电平**. The markers show the threshold. Set it above the noise in a pause and below ordinary speech. Louder noises can trigger the effect. In rehearsal, the desk uses the selected microphone or its test signal. Check presenter speech during scene output.
4. Set **降至** to the percentage of background amplitude to keep. A 25% floor produces a 75% reduction. The stream, recording and monitor show reductions separately for media and system sound. If the microphone only goes to the recording, that microphone cannot trigger ducking on the stream.
5. During a show use **本场讲话压低 → 应用本场压低** to change just this effect. The meter markers continue to show the applied settings while you edit. **放弃压低调整** restores them in the editor. A new session or mixer revision drops the old draft. The general **应用调音台参数** command copies the entire rehearsal mix, including these controls. In a Windows room choose **应用混音**.

For an offline exercise, follow the [two-tone rehearsal](sound-desk.md#试验讲话压低). The [Windows guide](../packaging/windows/studio.md#讲话时自动压低背景音) covers these controls in Chinese.

## Timing and levels

| Parameter | Range | Default | 轻柔伴奏 | 突出解说 |
| --- | --- | --- | --- | --- |
| Threshold | −60 to −6 dBFS | −36 dBFS | Keep current | Keep current |
| Background retained | 0–95% | 25% | 55% | 15% |
| Attack | 5–500 ms | 40 ms | 100 ms | 20 ms |
| Hold | 10–2000 ms | 240 ms | 350 ms | 450 ms |
| Release | 20–3000 ms | 400 ms | 850 ms | 300 ms |

Both presets keep the trigger and target. **恢复压低默认值** restores all five defaults, either speaker as trigger and media as the only target. A floor of zero can silence that background for the duration of the hold.

- Each output measures its selected speech inputs independently after routing, input processing and fader gain. Every 480 samples at 48 kHz the louder RMS value is compared with the threshold. Voices of opposite polarity cannot cancel each other's trigger. The trigger meter reports the loudest complete 10 ms window ending in the latest audio block.
- A qualifying window starts the attack and renews the hold. Hold time runs from the last qualifying window. If an isolated sound lasts less than the attack and the hold is short, the background may begin recovering before reaching the floor.
- Each target ramps from its current gain. Switching targets releases the previous one. Disabling the effect recovers over the active release time. Master mute clears the detector and both ramps. The output limiter runs after summing.
- The [shared mixer](../crates/program/src/mix/ducking.rs) keeps the original 512 PCM threshold for the default setting. The existing `duck_background` switch remains valid. Default tuning is omitted from serialized levels. Custom tuning requires a complete validated `ducking` object. A running worker reports capability with `mix.custom_ducking`. These settings stay local to a mix and are excluded from exported scenes.

## Local regression

Use the workspace root. The packaged Windows checks require FFmpeg and FFprobe on the path and an installed local Chinese synthesis voice. The desktop test uses simulated inputs. The ignored tests use loopback receivers and disposable recordings.

```powershell
cargo test --locked --workspace --lib -- mix::
cargo test --locked --workspace --bin orange-streaming -- ducking --nocapture
cargo test --locked --workspace --bin orange-media-worker -- ducking_settings
cargo xtask package-portable
$env:ORANGE_TEST_PROGRAM_WORKER = (Resolve-Path target/portable-0.2.182/orange-media-worker.exe).Path
cargo test --locked --workspace --test interop -- routing::ducking:: host::mixed_speech_live_faders_and_ducking_in_aac routing::mixed_speech_switches_between_stream_and_recording_while_monitor_solos routing::live_sends_split_aac_keep_video_and_allow_monitor_reconnects host::mixed_speech_stops_on_interrupt_and_cut_while_music_continues --ignored --test-threads=1 --nocapture
```

The desk test measures 440, 660 and 880 Hz components in each bus over ten seconds. The [worker test](../apps/media-worker/tests/interop/ducking.rs) keeps a 500 Hz reference tone under a Chinese announcement. It decodes streamed and recorded AAC and samples the local monitor feed in the same five programme windows. It checks the amplitude in each route, speech isolation, recovery after interruption, packet spacing and the receiver's programme origin. A speaking voice can contribute some energy at 500 Hz, so measured tone amplitudes need a wider tolerance in those windows.

Real microphones, loudspeaker feedback, device changes, platform playback, long runs and native Mac audio require separate checks.
