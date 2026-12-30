# Corner zoom transitions

Use a corner zoom to show a close-up of a product or a second presenter and then return to the wide shot. The moving picture scales as a whole. Keep important detail on the opposite side of the stationary picture until the transition is complete.

| Anchor | Bring in the next scene | Return to the underlying scene |
| --- | --- | --- |
| Lower left | 从左下放大 | 向左下缩小 |
| Lower right | 从右下放大 | 向右下缩小 |

## Prepare the two views

1. Save a wide shot and a close-up. In **转场预演…**, put the wide shot first and the close-up second. Choose **从右下放大** at 800 ms and pause halfway. The close-up should fill the bottom right quarter of each canvas. Its full composition remains visible. The wide shot stays in place.
2. Use **交换** and **向右下缩小** to rehearse the way back. Check both orientations for covered captions. The [rehearsal](transition-rehearsal.md) uses static layouts and does not take a scene.
3. Apply the effect to a manual take or a playlist step. For a manual take, close rehearsal, check the live inputs, prepare the actual next scene and use the normal take control. On the return take, select the wide shot as the next scene.
4. To try all four effects, open an empty **场景轮播** and choose **填入缩放示例**. The draft uses your first two saved layouts. It cuts to the second scene, grows the first from the lower left, shrinks it back and repeats from the right. Each move takes 800 ms and each two-second hold starts after the move. The last scene stays on screen. Review the list before confirming it. A recording-only run needs no streaming account.

[ZoomTour.orange-playlist](../assets/templates/ZoomTour.orange-playlist) is an importable version for the original two unmodified layouts. File import still verifies both scene fingerprints. Playlists with any corner zoom use format 7, including lists with a manual hold, palette, linked card, slide or media fade. These playlists, their room transfers and backups need version 0.2.183 or later. Removing the last zoom restores the minimum format required by the other steps. The scene format is unchanged.

## Clock and rendering

[The compositor](../crates/program/src/scene/transition/motion/zoom.rs) uses an eased fraction of the 48 kHz programme clock for both dimensions. A half-size picture covers one quarter of the frame. The fixed corner stays at the canvas edge. Pixel centres are bilinearly sampled from the fully composited picture. A short shadow falls only on the exposed lower picture and fades at both ends. Sampling from the anchor outward allows the worker to resize the incoming picture in place with a column lookup table.

During a live take both scenes keep updating. The existing sample-by-sample audio crossfade runs independently of visible area, so a shared audio bed keeps its level. The control applies to composed scenes. An external RTMP relay still takes its transitions upstream.

## Reproduce locally on Windows

```powershell
cargo test --locked -p orange-program -- scene::transition::
cargo test --locked -p orange-streaming --bin orange-streaming -- zoom_tour_checks_version new_effects_survive_room transition_preview::
$env:FFMPEG_BIN = (Resolve-Path target/interop/tools/ffmpeg/ffmpeg-9.0.2-essentials_build/bin).Path
$env:ORANGE_TEST_PROGRAM_WORKER = (Resolve-Path target/portable-0.2.185/orange-media-worker.exe).Path
$env:ORANGE_TEST_MEDIA_WORKER = $env:ORANGE_TEST_PROGRAM_WORKER
$env:ORANGE_OUTPUT_TEST_HOME = (New-Item -ItemType Directory -Path (Join-Path $env:TEMP ([guid]::NewGuid().ToString()))).FullName
$env:LOCALAPPDATA = $env:ORANGE_OUTPUT_TEST_HOME
cargo test --locked -p orange-media-worker --test interop -- four_corner_zooms --ignored --nocapture --test-threads=1
cargo test --locked -p orange-streaming --bin orange-streaming -- zoom_tour_executes --ignored --nocapture --test-threads=1
```

[Pixel tests](../crates/program/src/scene/transition/motion/zoom/tests.rs) compare small, odd and one-dimensional canvases to a separate floating-point implementation. The [receiver exercise](../apps/media-worker/tests/interop/zoom.rs) tracks the colours of all four quadrants through 25 and 30 fps transitions, checks an independent portrait recording and both loopback receivers, and measures the shared and changing audio tones. It cannot establish platform playback or physical capture performance.
