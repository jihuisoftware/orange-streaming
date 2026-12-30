# Cover and reveal transitions

In Orange Streaming 0.2.175, use a slide when one scene should stay anchored while another moves. For example, slide a product close-up over a presenter, then slide the close-up away to return to the presenter. No animation file or external renderer is required.

## Choose a direction

The arrow describes the travel of the **moving** picture. Cover brings the new picture on top. Reveal moves the old picture away. Push moves both scenes and wipe changes the visible area without moving either picture.

| Motion | Cover | Reveal |
| --- | --- | --- |
| Left | 向左覆盖 · new enters from the right | 向左移出 · old leaves to the left |
| Right | 向右覆盖 · new enters from the left | 向右移出 · old leaves to the right |
| Up | 向上覆盖 · new enters from below | 向上移出 · old leaves at the top |
| Down | 向下覆盖 · new enters from above | 向下移出 · old leaves at the bottom |

1. In the studio or Windows room, place the next layout in preview. Open **转场预演…** and choose a slide. Try **向左覆盖** at 800 ms. Pause at halfway and inspect the stationary canvas and the moving seam in both aspect ratios.
2. Apply the choice to the manual transition or a playlist draft. Review actual capture, masks and audio before taking the scene. Rehearsal uses [layout placeholders](transition-rehearsal.md) for live inputs.
3. Make the take using the standard controls. To return, [recall the previous layout](scene-recall.md) for preview and choose **向右移出**. The second transition slides the close-up back toward the right.
4. For a recording-only demonstration, open **场景轮播** on an empty list and click **填入滑动示例**. The first step cuts to the second saved scene. Four pairs of slides alternate the first two saved layouts, with a two-second hold after each transition. Review the sources and confirm the playlist separately.

The built-in example adapts to local scene IDs. Importing [SlideTour.orange-playlist](../assets/templates/SlideTour.orange-playlist) checks the original two default layouts by content. A playlist containing a slide uses format 5. An [operator hold](operator-holds.md) raises the minimum to format 6 and a [corner zoom](corner-zooms.md) raises it to format 7. Format 5 supports slides, including when it contains a palette, linked card or audio fade. Format 5 playlists, backups and room transfers require 0.2.175 or newer. Removing the last slide lets the writer choose the earlier format required by the remaining entries. Unrecognized effects and inconsistent version numbers are rejected before replacement.

## Timing and rendering

The [slide compositor](../crates/program/src/scene/transition/motion/slide.rs) calculates distance from the programme sample count with smooth acceleration and deceleration. It copies the visible part of the opaque moving layer without rescaling. The lower picture keeps updating. A quadratic shadow falls only on its exposed edge and fades at entry and exit. The ramp is bounded at 96 pixels. Both orientations use the same eased fraction of their own width or height.

The existing 120–2,000 ms range and 40 ms steps apply. The audio path retains its linear sample-by-sample crossfade and shared source handling. Captions and attribution follow the existing final-canvas rules.

## Regression

Use a fresh Windows PowerShell session and the matching portable directory. The tests use local sources and loopback receivers.

```powershell
cargo test --locked -p orange-program -- scene::transition
cargo test --locked -p orange-streaming --bin orange-streaming -- slide_tour_is_versioned transition_rehearsal_preserves new_effects_survive_room
$env:FFMPEG_BIN = (Resolve-Path target/interop/tools/ffmpeg/ffmpeg-9.0.2-essentials_build/bin).Path
$env:ORANGE_TEST_PROGRAM_WORKER = (Resolve-Path target/portable-0.2.183/orange-media-worker.exe).Path
$env:ORANGE_TEST_MEDIA_WORKER = $env:ORANGE_TEST_PROGRAM_WORKER
$env:ORANGE_OUTPUT_TEST_HOME = (New-Item -ItemType Directory -Path (Join-Path $env:TEMP ([guid]::NewGuid().ToString()))).FullName
$env:LOCALAPPDATA = $env:ORANGE_OUTPUT_TEST_HOME
cargo test --locked -p orange-media-worker --test interop -- sliding_layers_keep_the_underlying_scene_in_place_at_both_rates --ignored --test-threads=1 --nocapture
cargo test --locked -p orange-streaming --bin orange-streaming -- slide_tour_executes_all_eight --ignored --test-threads=1 --nocapture
```

The [pixel tests](../crates/program/src/scene/transition/motion/slide/tests.rs) use coordinate-tagged pictures, tiny and odd dimensions, both orientations and both frame rates. The [receiver tests](../apps/media-worker/tests/interop/slides.rs) use distinct quadrants to distinguish a moving sheet from a push or wipe. They sample decoded frames outside compression and shadow boundaries, check timestamps and compare the shared and changing test tones. The [playlist exercise](../apps/desktop/src/production/tests/rotation.rs) checks operator confirmation and the actual programme times of each saved step. See [the development log](progress.md) for measurements.
