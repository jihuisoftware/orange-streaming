# Layer motion

Orange Streaming 0.2.120 adds scene-relative motion to both the independent studio and the room editor. Use it to move a presenter into a corner, bring a product label on screen or animate a waiting scene without rendering a new video file.

## Try Orange Dawn

Choose **添加动效示例** to append the included waiting scene. This creates a new draft scene without switching the programme. You can also [download the scene](../assets/templates/OrangeDawn.orange-scene) and use **导入场景包**. The sun, clouds, reflected light and titles use ordinary editable layers. The scene uses all 12 slots. Remove a decorative layer before adding another source. No audio, capture permission, model or avatar is needed.

The following frames were rendered by the scene compositor at 2.4 seconds. The title stays above the horizon in both layouts.

| Landscape | Portrait |
| --- | --- |
| ![Landscape waiting scene](evidence/windows-0.2.120-orange-dawn-landscape.png) | ![Portrait waiting scene](evidence/windows-0.2.120-orange-dawn-portrait.png) |

For a visible countdown that follows the same scene clock, see [scene timers](scene-timers.md).

## Edit a track

Select the start or a specific key to [resize and align the layer](canvas-editing.md) on the draft. Editing the selected key leaves the other keys and the opposite canvas intact.

1. Select a canvas and an unlocked visual layer. Set the initial position and dimensions. Under **图层动效**, choose **添加位置关键帧**, **淡入显示** or **缩至右下角**. These shortcuts create an editable key at one second.
2. Select **起点** or a time button. Drag the layer in the preview, or edit its coordinates and dimensions. A drag changes only the selected position. The regular layout supplies the starting rectangle. Each key also has an opacity multiplier, applied on top of layout opacity and any [media fade](media-fades.md).
3. Choose how to reach the selected key. **匀速** is linear, **缓入缓出** eases at both ends and **瞬切** holds the previous state until the key. Use **追加一帧** to extend a track, or seek on **首轮定位** and choose **在此插帧**. Insertion samples the curve at that point. A new smooth key also changes the easing on the two adjacent intervals.
4. Choose **停留** to hold the final pose, **循环** to jump back to the start or **往返** to reverse. Scrubbing shows the first pass, including the exact last key even when playback normally loops at that time. **重播动效** starts another rehearsal from zero. These controls do not pause media, seek subtitles or change anything already on air.
5. Edit the other canvas independently. Copying a track overwrites that canvas's keyframes, starting multiplier and repeat mode. It retains its starting rectangle, crop and styling. Use undo to restore the previous draft. **移除本画幅动效** removes only the current track.

See the [Windows operator guide](../packaging/windows/studio.md#图层动效与关键帧) for the controls in Chinese.

## Timing and visibility

[Live layer controls](live-layers.md) multiply the animated opacity on each canvas. Changing a target leaves the keyframe clock running.

The first accepted scene frame establishes time zero, even when the worker has already spent time [preloading the scene](studio-output.md#预载下一场景). Both canvases use the same elapsed count on the 48 kHz programme clock. During a [transition](transition-rehearsal.md), the outgoing scene keeps its old clock and the incoming scene starts at the beginning of the transition. A new take starts its motion again. A retried request for an already accepted take does not restart the clock.

The compositor evaluates the current pose from elapsed time. A skipped frame does not delay later keys. Even a cached video frame can change position and size. Attached subtitles follow their picture and keep their own cue timing. An avatar's own animation, a media loop and the audio mix continue independently. A media restart does not restart layer motion.

**An invisible moment is still part of the running scene.** Reducing keyframe opacity to zero does not release a camera, disable capture protection, silence a source or stop a presenter. Use the normal source, mixer, standby and takeover controls for those operations. Audio-only layers support audio fades and have no picture track.

A [scrolling announcement](scrolling-text.md) shares the take clock. The layer track moves or fades its viewport while the text scrolls inside it.

## Portable scene data

The optional `motion` field is stored on a layer. Positions and dimensions are thousandths of the canvas. The track below makes a layer visible while shrinking it to a lower-right inset, then holds it there.

```json
{
  "motion": {
    "landscape": {
      "start_opacity": 0,
      "repeat": "once",
      "keys": [
        {
          "at_ms": 1000,
          "bounds": { "x": 650, "y": 650, "w": 320, "h": 320 },
          "opacity": 100,
          "interpolation": "smooth"
        }
      ]
    }
  }
}
```

Each canvas accepts 1–16 ordered keys. The minimum spacing, including the interval from time zero, is 40 ms. The last key must be within 600,000 ms. Opacity ranges from 0 through 100. Positions, size and opacity are validated on load. The scene bundle allows 60 KiB of JSON to accommodate dense tracks. Media and image limits are unchanged. Empty motion settings are omitted. Use version 0.2.120 or later on editors and worker nodes receiving animated scenes.

## Reproduce the checks

The default suite covers interpolation, first-pass seeking, malformed data, cached rendering, full tracks on both canvases, drag and undo, reloading saved scenes and importing the built-in example. To render the two example frames, point `ORANGE_TEST_MOTION_PREVIEWS` at a new, empty directory before running the suite.

```powershell
cargo test --workspace --locked
$env:FFMPEG_BIN = (Resolve-Path -LiteralPath target/interop/tools/ffmpeg/ffmpeg-9.0.2-essentials_build/bin).Path
$env:ORANGE_TEST_PROGRAM_WORKER = (Resolve-Path -LiteralPath target/portable-0.2.160/orange-media-worker.exe).Path
cargo test --workspace --locked --test interop -- transitions::motion:: --ignored --test-threads=1 --nocapture
```

The [native test](../apps/media-worker/tests/interop/motion.rs) preloads a marker for 900 ms, tries a changed keyframe, dissolves the accepted scene in and out, then returns with a direct cut. FFmpeg independently decodes the two loopback outputs and the portrait recording. The test compares all four edges and brightness against known coordinates at packet times, including the reverse leg, both transitions and the return to the scene.

For an isolated team transfer and profile restore, use a matching server and the PostgreSQL test tools described in [team scenes](team-scenes.md#团队房间取回与还原). The fixture verifies the complete layer definitions on both sides of the restore.

```powershell
$env:ORANGE_TEST_PG_BIN = (Resolve-Path target/postgres-tests/pgsql/bin).Path
$env:ORANGE_TEST_TEAM_SERVER = (Resolve-Path target/portable-0.2.160/orange-team-server.exe).Path
node tools/test-support/team-studio.mjs "target/interop/team-motion-$([guid]::NewGuid()).json"
```

Local previews and loopback tests cannot establish real capture performance, remote viewing quality or migration between Windows and macOS.
