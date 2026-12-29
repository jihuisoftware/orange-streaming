# Crop a source in the draft

Orange Streaming 0.2.149 adds a visual crop tool for windows, displays, cameras, still images, slideshows and local MP4s. The crop controls which part of an input is visible inside a layer. Use [canvas placement](canvas-editing.md) to move or resize the layer itself.

## Frame a demonstration

1. In the studio or the Windows room, choose landscape or portrait and select an unlocked, visible picture layer. Click **画布裁剪** above the draft. Check the layer number. The orange outline follows the actual source image, excluding letterbox space. Other layers can still obscure it.
2. Drag in either direction to draw the part to keep. Drag the middle to pan. Drag an edge or corner to refine the box. Hold Shift while dragging a corner to preserve the box proportions. The grid marks thirds. Click **重选区域** to start over.
3. For a centred starting box, choose **匹配图层**, **16:9**, **9:16** or **1:1**. The calculation uses the source pixel dimensions and accounts for rotation. The layer preset uses the current position in its animation. The presets set the initial selection. Dragging afterwards is free. **拉伸填满** still stretches the crop into the layer.
4. Check **预览裁剪**. This runs the proposed composition locally with its masks, crop, effects and current source. **返回框选** keeps the selection for further edits. Press Escape or choose **取消裁剪** to discard it.
5. Click **应用裁剪** to save a single edit. Check the other canvas before preloading and taking the scene. The crop applies throughout the layer's motion and to every image of a slideshow in that orientation. Review all pictures when a slideshow mixes aspect ratios.

The [Windows guide](../packaging/windows/studio.md#在画布上裁剪来源) follows the Chinese controls. An existing crop sets the limits of a new selection. To bring back excluded content, leave the crop tool and reset **裁剪** in the inspector first. Use undo or redo for a previous edit. The editor disables preview for unchanged or undersized candidates. A crop must retain at least 1% of each original dimension.

## What remains private

The operator sees the composited preview. The tool draws its handles and grid on that preview and reads geometry from the renderer. The selection and temporary result stay out of the saved draft until confirmation. The editor blocks a manual take while the tool is active. Switching orientation, changing the selected layer or losing the source cancels the edit. A resolution change invalidates the selection when observed by the renderer. Inspect the content again after a window scrolls or a camera moves, even if its dimensions have stayed the same.

**Original media remains intact.** Portable packages, backups and shared assets can include the whole original. Anyone who has the original file can see parts outside the crop. Use [source masks](source-masks.md) to cover sensitive regions of the composed picture. Check the receiving side before sending live material. To share only placement, see [asset-free layouts](asset-free-layouts.md).

## Coordinates and verification

The [view mapping](../crates/program/src/scene/privacy.rs) maps a selection inside the fitted picture through the previous crop, quarter-turn rotation and flips. The displayed selection uses thousandths of the visible image, allowing subpixel placement on the small preview. The saved rectangle uses thousandths of the unrotated original. Crop edges round to the nearest unit. Mask edges continue to round outwards. The existing scene format carries the resulting crop, with independent landscape and portrait layouts.

Run the [editor tests](../apps/desktop/src/relay/scenes/placement/crop/tests.rs) and the [local output exercise](../apps/desktop/src/production/tests/cropping.rs) on a Windows x64 development host with the project FFmpeg tools. Use an isolated fresh output directory.

```powershell
cargo test --locked --workspace
cargo xtask package-portable
$env:FFMPEG_BIN = (Resolve-Path target/interop/tools/ffmpeg/ffmpeg-9.0.2-essentials_build/bin).Path
$env:ORANGE_TEST_MEDIA_WORKER = (Resolve-Path target/portable-0.2.182/orange-media-worker.exe).Path
$env:ORANGE_OUTPUT_TEST_HOME = (New-Item -ItemType Directory -Path (Join-Path $env:TEMP ([guid]::NewGuid()))).FullName
cargo test --locked --workspace --bin orange-streaming -- crop_windows_reach_both_receivers_after_confirmation --ignored --test-threads=1 --nocapture
```

The fixture uses a synthetic MP4 with a test tone at 25 fps and a silent PNG at 30 fps. Each case checks a crop, a rotated portrait crop, a second crop inside it, a scene package round trip, a blocked early take, a preload and a confirmed cut. It decodes landscape and portrait loopback streams plus a clean MP4. The checks look for excluded red markers, measure the black mask edges, compare colour orientation and check packet cadence and the audio boundary. Separate acceptance is needed for cameras, live windows, real providers and native macOS execution.
