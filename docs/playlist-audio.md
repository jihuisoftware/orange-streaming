# Automate media gain in a scene playlist

Orange Streaming 0.2.152 adds optional audio changes to the independent studio's scene playlist. [Windows rooms](room-playlists.md) also support these changes from 0.2.161. For example, hold the background track at 25% for a spoken introduction, bring it back to 100% during a demonstration, then fade it out for a closing slide. Keep the recording or operator monitor at its own level throughout.

## Prepare a run

1. Open **录制与推流 → 场景轮播**. Add scenes, choose their transitions and set the hold conditions. Each appearance has separate settings, even when the same scene appears twice.
2. Check **切入时调整素材音量** on an item. Choose at least one target. **推流目标**, **录像目标** and **监听目标** are independent. Enter an integer from 0 through 100. An unchecked lane keeps its current level or continues the fade already in progress.
3. Set a duration from 0 through 10,000 ms. Choose **立即切换音量** for an immediate change or **还原三路音量** to target full gain on all three lanes. Changing the item's selected scene clears its associated audio settings and card link.
4. Start local recording or streaming. Choose **核对轮播…** and review the scene order, targets, duration, devices and any linked cards. Confirm the run. If someone changes the live mix's media fade revision before launch, review the list again.
5. Watch the next item and the [live media panel](live-media-fades.md). The [Windows steps](../packaging/windows/studio.md#随场素材淡变) use the application's Chinese labels.

A percentage scales the current scene's media and test tone. Full gain respects all prior clip, routing, mute and ducking settings. A gain of zero removes the media contribution from that lane. Microphone, system sound and presenter speech have separate paths.

## Timing and live priority

The worker waits until the prepared scene has passed the take checks. A cue starts on the first frame of the scene, including the first frame of a dissolve. The 48 kHz audio clock drives the ramp. A later cue can retarget an unfinished ramp from its instantaneous gain. Preloading alone cannot change the sound.

**暂停轮播** holds playlist advancement. Media playback and a fade already running continue. Cancelling a list prevents later cues. A completed or stopped list leaves the current gains and any started ramps in place. The [automatic end option](playlist-end.md) does not extend a hold to wait for a fade. Emergency standby ends the playlist, silences the programme and holds the current levels. Check them after resuming.

During a run, apply a [manual change](live-media-fades.md) to take control of the selected lanes. For example, if you set streaming to 25%, later entries still control recording and monitoring but skip streaming. This priority survives a new round and reattaching the studio to its background worker. A same-frame manual change wins. You can also explicitly apply a matching target to take control without changing the level. Starting a newly reviewed playlist releases this ownership.

## Settings and receipts

The same settings travel in a room, its backup and an exported `.orange-playlist` file. Lists containing fades use version 3 and require a 0.2.152 or newer reader. Lists with only card links keep version 2. Ordinary lists keep version 1. [Card text and voice approvals](scene-cards.md) retain their own handling. Live control revisions, capture identities and manual overrides are excluded from the saved playlist.

This example is the optional field inside one playlist entry. The monitor is omitted and remains unchanged.

```json
{
  "media_fade": {
    "fade_ms": 800,
    "targets": { "stream": 50, "recording": 75 }
  }
}
```

Session history and JSONL exports use `media_fade` records. A scheduled record includes the run, round, item, scene and requested settings. In stream, recording and monitor order, the `to` array gives the applied targets in millionths. Null means that the automation did not change the lane. A requested lane with a null result was under manual control. A fully overridden cue records `overridden` and leaves the gain revision unchanged.

## Local regression

Use Windows x64, the workspace FFmpeg tools and a fresh profile. The [fixture](../apps/desktop/src/production/tests/media_fade/playlist.rs) generates a 750 Hz test tone. It uses two local RTMP receivers, an MP4 recording and the software monitor feed. No microphone, speakers, model or public channel is needed.

```powershell
cargo test --locked --workspace
cargo xtask package-portable
$env:FFMPEG_BIN = (Resolve-Path target/interop/tools/ffmpeg/ffmpeg-9.0.2-essentials_build/bin).Path
$env:ORANGE_TEST_MEDIA_WORKER = (Resolve-Path target/portable-0.2.169/orange-media-worker.exe).Path
$env:ORANGE_OUTPUT_TEST_HOME = (New-Item -ItemType Directory -Path (Join-Path $env:TEMP ([guid]::NewGuid()))).FullName
cargo test --locked --workspace --bin orange-streaming -- playlist_fades_start_on_the_first_frame_and_keep_manual_control --ignored --test-threads=1 --nocapture
```

At 25 and 30 fps, the test runs two rounds of a saved list, checks a stale launch, pauses the list, takes over streaming manually, resumes and closes the original controller. It compares exported trigger samples with fade receipts, checks the cut and dissolve boundaries and measures the four output envelopes. Device behaviour, platform playback, long-running sessions and native Mac execution need separate verification.
