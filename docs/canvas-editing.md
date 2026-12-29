# Resize and align layers on the canvas

The studio and Windows room use the same draft editor. In 0.2.148 you can resize a layer directly on either canvas and line up an inset, title or presenter with nearby content. These operations require no device or AI service. The [Windows guide](../packaging/windows/studio.md#在画布上缩放和对齐图层) uses the labels in the application.

To change which part of a source appears within the layer, use [source cropping](source-cropping.md). Resizing the layer changes its placement on the canvas.

[Copy layers between scenes](layer-reuse.md) to start from an existing arrangement. Each copy can then be positioned independently. To align several copies, [arrange multiple layers](layer-arrangement.md) and save them as one edit.

## Place a picture in a corner

1. Choose the landscape canvas, select the layer from the picture or layer list and check that it is unlocked and visible. The orange outline shows the layer's placement rectangle. Grey outlines indicate a locked layer or an animation position that cannot be edited.
2. Drag the inside to move the layer. Drag a side handle to change one dimension. A corner changes both dimensions while keeping the opposite corner fixed. Hold **Shift** during a corner drag to keep the original box proportions. Very small boxes hide some handles to leave room for movement. The numerical fields remain available.
3. Open **参考框** and choose **留白 5%**. Use **对齐图层 → 右对齐**, followed by **底部对齐**. This puts a small inset against both inner edges. Use **画布居中** to centre it. **铺满参考框** changes the whole rectangle. Turn off the frame for edge-to-edge alignment. The controls always keep the layer inside the canvas.
4. Select portrait and place the same layer independently. Review the crop and any [source masks](source-masks.md) after resizing. The frame helps composition. Actual platform overlays can cover different areas.
5. Check the two layouts before taking the saved draft. In the studio, preload the draft and use **F9** or the take button when ready. A layer in an active programme keeps its previous geometry until the scene changes.

## Precise movement

**吸附** is on by default. When moving, edges snap to edges and centres to centres. When resizing, the dragged edge can also meet the centre of another layer. Close matches display cyan guides. Hold **Alt** (Option on a Mac keyboard) to bypass snapping temporarily. Turn the checkbox off to keep free movement for the current editor.

- Guides use the canvas, the optional 5% or 10% margin and eligible layers on this canvas. A locked peer can be a reference. Hidden, fully transparent and audio-only layers are skipped. Playing motion tracks are excluded as targets. A selected point in a motion track can be aligned with other inspected tracks.
- The snap radius is six UI points, capped at 25 thousandths of the relevant canvas dimension. Shift projects the pointer onto the box diagonal in screen coordinates. If two candidate guides disagree, a single feasible scale keeps the aspect ratio subject to integer rounding.
- The readout gives X, Y, width and height in thousandths. For example, X 200, Y 200, width 700 and height 300 span 20% to 90% horizontally and 20% to 50% vertically. The minimum width and height are each 1% of the canvas.
- For [animated layers](layer-motion.md), select the start or an individual key. Scrubbing between keys, pausing playback between keys and playing an animation leave it read-only. A drag changes only the selected key or base layout. The opposite orientation, crop, timing, effects, audio and masks are preserved.

## Save and cancel

During a drag the preview compositor uses temporary geometry. The saved deck, history and programme stay unchanged. Press **Esc** to cancel. Loss of focus, a changed canvas scale or a changed target cancels the gesture. Release the mouse to commit one edit. Use **撤销** or **重做** to go back or forward. If saving fails, check the editor's error and retry before taking the scene.

The primary draft surface owns all handles. The clean comparison is a reference image. While drawing a source mask, pointer input belongs to the mask tool. Guides, coordinates and handles are drawn on top of the editor texture and cannot become scene assets. Only the usual placement coordinates are saved. A new editor starts with snapping enabled and the margin frame off.

## Local regression

Use the workspace root and a fresh disposable profile. The [pointer tests](../apps/desktop/src/relay/scenes/placement/tests.rs) cover the editor, keyframes, modifier keys and undo. The [output test](../apps/desktop/src/production/tests/placement.rs) uses a synthetic scene, two loopback RTMP receivers and a clean landscape MP4. It verifies the actual take boundary and placement without a camera, account or speech engine.

```powershell
cargo test --locked --workspace
cargo xtask package-portable
$env:FFMPEG_BIN = (Resolve-Path target/interop/tools/ffmpeg/ffmpeg-9.0.2-essentials_build/bin).Path
$env:ORANGE_TEST_MEDIA_WORKER = (Resolve-Path target/portable-0.2.180/orange-media-worker.exe).Path
$env:ORANGE_OUTPUT_TEST_HOME = (New-Item -ItemType Directory -Path (Join-Path $env:TEMP ([guid]::NewGuid()))).FullName
cargo test --locked --workspace --bin orange-streaming -- canvas_placement_stays_private_until_a_preloaded_take --ignored --test-threads=1 --nocapture
```

At 25 and 30 fps, the test attempts a take mid-drag, finishes both layouts, preloads the saved scene and takes it. FFmpeg decodes every frame at 320 × 180 or 180 × 320. The checks compare the coloured box edges with the expected coordinates, detect possible editor overlay colours and check video and audio packet timestamps. This exercise measures the local receivers and recording. Hardware, real provider playback and native macOS operation require separate checks.
