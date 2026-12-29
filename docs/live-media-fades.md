# Fade live scene media

Orange Streaming 0.2.151 lets an operator change how much of the current scene's media reaches each mix. For example, fade a backing track out of the public stream, keep it quiet in the recording and listen at its original level on the monitor. Music, audio from video clips, and the scene's sync tone share this control. The microphone, system sound and presenter voice keep their own settings.

In the independent studio, [schedule changes per playlist item](playlist-audio.md). Applying a manual change takes control of the selected lanes for the rest of that run. Other lanes continue on schedule.

To silence the microphone or system sound while keeping the media audible, use [input mute locks](input-mutes.md).

## During a show

1. Start a local scene programme in the independent studio or a Windows room. Open **素材淡变**. The [Windows instructions](../packaging/windows/studio.md#播出中调整素材音量) follow the Chinese interface. The panel appears only when the connected worker advertises this feature.
2. Set the fade time in milliseconds, from 0 through 10,000. **立即** applies the target on the next programme block. The initial duration is one second.
3. Set individual percentages for **推流**, **录像** and **监听**. For the example above choose **推流淡出** and **录像降至 25%**. Leave the monitor row unchanged. **三路淡出** and **三路还原** stage all three lanes.
4. Check the highlighted changes and choose **应用素材淡变**. The worker starts the changed lanes on the same sample. To change a running fade, set a new target and apply again. The next fade begins at the gain reached on that sample. Unedited lanes keep their original timeline.
5. Check the indicated gains, then use [output monitoring](output-monitoring.md) to listen to the actual stream or recording if needed. Adjusting the monitor lane affects the normal monitor mix. Selecting the public or recording tap plays that tap's own mix.

A target of 100% restores the level from the existing settings. A 50% target halves the signal amplitude, roughly a 6 dB reduction. This control can only attenuate media. Existing clip volume, mute, [routing](sound-desk.md), file fades and [speech ducking](speech-ducking.md) continue to apply. An input that has no route stays silent. Use the mixer or emergency cover to mute the whole programme.

## Session and standby behaviour

The worker holds the three settings across scene cuts, transitions, recording stops and a desktop reconnection to the same active show. Gains also affect media that starts later. Reduced levels remain visible with the panel collapsed. New shows start at 100% on all three lanes. Scene drafts, exported files and device selections are unchanged.

The first frame of emergency cover silences the output and holds any active fade at that frame's exact gain. A queued change overtaken by cover is cancelled. Leaving standby keeps the held levels. Check them before resuming and apply a fresh change if necessary. **清空待调整项** clears unsent edits only.

This panel controls local scene sessions. Use the [team console](team-media-fades.md) for a scheduled scene. It adjusts only the public mix across all output sizes. Standalone test-pattern mode, external RTMP relay and full-screen presenter mode have no scene media panel. For a preplanned fade belonging to a particular file, use [media fades](media-fades.md).

## Clock and receipts

The [shared controller](../crates/program/src/mix/media_fade.rs) uses absolute 48 kHz sample positions and linear amplitude ramps. Gains are represented in millionths. Scene crossfades and media delay run first. The operator gain is applied to the three wide media sums before other inputs join and the final limiter operates.

The authenticated local `media_fade` command is scoped to the session, the standby revision and a dedicated fade revision. Targets are optional integer percentages for stream, recording and monitor. At least one lane is required. Repeating the latest identical request returns its revision. A different stale edit cannot change the mix. This revision is independent of the mixer's device and routing revision.

The session timeline and local JSONL export record the programme sample, revision, duration, starting gains and requested targets. Array order is stream, recording, monitor. A null target leaves that lane unchanged. Outcomes include `applied`, `held` and `cancelled`. An applied receipt identifies the start of a command. The monitor readings show how far the gain has moved.

## Reproduce the local checks

Run on Windows x64 with the workspace FFmpeg tools and an isolated new profile. The [output test](../apps/desktop/src/production/tests/media_fade.rs) uses a generated 750 Hz tone, two loopback RTMP receivers, an MP4 recording and the worker's local software monitor feed. No device, model or public account is required.

```powershell
cargo test --locked --workspace
cargo xtask package-portable
$env:FFMPEG_BIN = (Resolve-Path target/interop/tools/ffmpeg/ffmpeg-9.0.2-essentials_build/bin).Path
$env:ORANGE_TEST_MEDIA_WORKER = (Resolve-Path target/portable-0.2.176/orange-media-worker.exe).Path
$env:ORANGE_OUTPUT_TEST_HOME = (New-Item -ItemType Directory -Path (Join-Path $env:TEMP ([guid]::NewGuid()))).FullName
cargo test --locked --workspace --bin orange-streaming -- media_fade_is_independent_per_bus_and_survives_reattachment --ignored --test-threads=1 --nocapture
```

The fixture checks the measured RMS envelope in all four outputs, a cut during a fade, emergency cover, background reattachment, an explicit return to full gain, stale and duplicate requests, AAC timing and the exported receipts. Core tests exercise individual samples, interrupted ramps, wide sums and separation from other inputs. Physical audio paths, native macOS playback and provider-side monitoring remain separate acceptance work.
