# Arrange multiple layers

Orange Streaming 0.2.172 adds **多选排版** to the [independent studio](scene-studio.md) and the Windows room scene editor. Move a title and its background together, line up presenter panels or distribute product images. All changes stay in the preview until you apply the arrangement. The group is temporary. The scene saves ordinary layer positions, so no new scene format is required.

## Try three panels

1. Save a scene with at least two layers. For this example, use three visible, unlocked pictures or solid rectangles. Choose landscape or portrait. Lock a full-screen background if it should remain fixed.
2. Click **多选排版**. The editor selects the current layer when it is eligible. Click labels to toggle layers by ID or click the canvas to toggle the top eligible layer under the pointer. **全选可排版图层** selects every eligible layer. **清空选择** clears the selection while keeping earlier edits in the temporary draft.
3. Choose **靠上** and then **水平等距** to create a row. Choose **靠左** and **垂直等距** to create a column. Check the thin outlines around individual layers and the handles on the outside rectangle.
4. Drag inside the selection to move it. Drag a handle to resize it. Hold Shift while dragging a corner to maintain the outer aspect ratio. To place the selection against an inset, choose **参考框 → 留白 5%** and **整组定位 → 整组靠右**. Hold Alt or Option to bypass snapping while dragging.
5. Choose **应用排版** to accept all changes in one save. Check the result. **撤销** and **重做** work on the complete edit. Repeat for the opposite canvas if needed. The editor does not make a linked group or modify the other canvas.
6. During a live session, check the preview and [preload the saved layout](studio-output.md#预载下一场景). Use the normal take control or F9 to publish it. You cannot take a pending arrangement. Any previously approved playlist or scheduled take retains its own settings.

## Rules and recovery

- Alignment inside the selection uses the outer edges or center of the selection. Group positioning moves every member by the same amount. Snapping ignores the selection itself and uses the canvas, reference frame and eligible neighboring outlines.
- Even spacing needs at least three layers. It sorts by center on the chosen axis, breaking ties by layer ID. It keeps the outer span and each layer's size. If the selected layers would have to overlap, the action leaves them unchanged. Move the endpoints farther apart or shrink a layer and try again. Rounding can change neighboring gaps by one thousandth of the canvas.
- Resizing maps both edges of each rectangle so touching edges remain joined. No layer may become narrower or shorter than one percent of the canvas. Releasing on an invalid size rolls back that drag. The position, size and timing of the other canvas stay intact. Crops, masks, stacking order, audio routing and clean-recording flags stay intact on both canvases.
- Locked, hidden, fully transparent and audio-only layers cannot be selected. For [animated layers](layer-motion.md), select the start or an exact keyframe before entering. When the timeline is running, the arrangement opens at the start. Only keys present at the displayed time can change. Static layers can still be edited alongside them.
- Press Escape during a drag to undo that gesture. A lost window focus or changed canvas scale also cancels the gesture. **重置排版** reverts the temporary geometry. Choose **取消排版** or press Escape when idle to discard the arrangement. A different scene or canvas invalidates the draft. If saving fails after applying, resolve the editor error and retry before a take.

## Reproduce

The [editor](../apps/desktop/src/relay/scenes/placement/arrange.rs) uses the same snap guides as [single-layer placement](canvas-editing.md). The [geometry](../apps/desktop/src/relay/scenes/placement/arrange/math.rs) operates in thousandths of the selected canvas.

```powershell
cargo test --workspace --locked --bin orange-streaming -- relay::scenes::placement:: legacy_room_stages_multiple_layers
```

For the [live exercise](../apps/desktop/src/production/tests/arrangement.rs), use a dedicated Windows PowerShell session and a matching portable build. The test creates loopback receivers and a clean MP4 in an isolated local profile.

```powershell
$env:FFMPEG_BIN = (Resolve-Path target/interop/tools/ffmpeg/ffmpeg-9.0.2-essentials_build/bin).Path
$env:ORANGE_TEST_MEDIA_WORKER = (Resolve-Path target/portable-0.2.181/orange-media-worker.exe).Path
$env:ORANGE_OUTPUT_TEST_HOME = (New-Item -ItemType Directory -Path (Join-Path $env:TEMP ([guid]::NewGuid().ToString()))).FullName
$env:LOCALAPPDATA = $env:ORANGE_OUTPUT_TEST_HOME
cargo test --workspace --locked --bin orange-streaming -- arranging_three_layers_stays_in_preview_until_taken canvas_placement_stays_private_until_a_preloaded_take --ignored --test-threads=1 --nocapture
```

At both 25 and 30 fps, the controller applies a row and a column as separate edits and attempts F9 during editing. It checks preloading and both connection IDs. FFmpeg decodes every picture. The receiver files must show three panels after the cut and the clean recording must omit the middle panel. See the [development log](progress.md) for measured results and outstanding acceptance tests.
