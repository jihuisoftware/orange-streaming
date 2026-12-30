# Move and resize on-air layers

Use **现场布局** in the independent studio or in a Windows room running a local scene. This control changes live pictures without restarting the source, reloading the scene or changing audio sends. A recording-only session works. External RTMP relay, full-screen avatars outside a scene and supervised team shows do not use this panel.

To switch repeatedly between two shots without leaving the scene, [save up to four layouts](layout-memories.md). One recall can restore positions and strength on both canvases.

## Try a product close-up

1. Prepare a scene with a background, a product photo and a presenter or camera. Leave the layers you want to move unlocked. Start a recording with the intended canvas. To see both controls, run a session with both canvases in use.
2. Open **现场布局**. Select the picture by layer number and type. On **横屏 16:9** choose **右下角**. On **竖屏 9:16** choose **左上角**. Each preset uses 30% of the canvas width and height with a 5% inset. Choose another layer to add it to the same change.
3. Drag inside the outlined draft to move it. Drag an edge or corner to resize. Hold Shift on a corner to preserve proportions, or Alt to bypass snapping. Escape cancels the active drag. Numeric fields use thousandths of each canvas dimension. The smallest width or height is 10 units.
4. Choose **立即到位** for an immediate change or set a duration up to 5,000 ms. Choose **核对布局调整…**. The diagram is a position guide and shows only eligible layers. It does not open a capture device or display their contents. Check what will be revealed behind each picture. Protect sensitive content with [source masks](source-masks.md).
5. Return with **返回布局设置** or click **确认调整播出布局**. Both canvas changes start at the same programme sample. Verify the actual stream and [clean recording](clean-recording.md) in the [output monitor](output-monitoring.md).

## Move and fade on the same frame

A presenter can shrink into a corner while a product photo takes focus. Start with a local recording. Use the current desktop and media worker together.

1. Open **现场布局** and select the presenter. Choose **右下角** in landscape, then use **同步强度 → 降到一半**. Select portrait and choose **左上角**. Leave the portrait strength unchanged to keep it fully visible there.
2. You can also adjust a different picture's strength while another layer moves. **淡出隐藏** sets a 0% multiplier. **恢复原强度** restores 100% of the authored picture, including any running animation and media envelope. Neither action starts a device or changes audio. To stage only fades without moving anything, use **现场图层**.
3. Choose a duration and **核对布局调整…**. Inspect every layer number, canvas, rectangle and strength. The diagram marks a target of zero in red. Check for content that would be exposed. **返回布局设置** keeps the draft editable. **取消此处强度** drops one pending multiplier. **放弃布局草稿** clears the entire draft.
4. Choose **确认调整播出布局** once. The worker starts all movements and fades at the same programme sample. The positions ease in and out while strength changes linearly. Both finish at the same deadline. **立即到位** changes both on the first eligible frame.
5. **撤回上次布局** recalls the previous positions and the linked strength targets, including after a desk handoff. A later independent strength edit protects those newer levels. In that case the layout undo recalls positions alone. **全部跟随原布局** also stages positions alone and clears unsent strength choices. Review the result before confirming.

In diagnostics a combined change has one `placement` and one `layer_mix` receipt with the same scene version, application time and outcome. Each track has its own revision. Invalid or stale targets reject the group before either revision is reserved. If standby intervenes after acceptance, neither part is applied. Old position-only commands and saved scene formats are unchanged.

## Reverse or interrupt a move

- Choose **撤回上次布局** to stage the targets from before the previous group. Choose **跟随原布局** for the selected canvas or **全部跟随原布局** for every override. Review and confirm again. **放弃布局草稿** only clears unsent choices.
- Moving a picture with an existing motion track overrides the rectangle. Its opacity keys and [live picture levels](live-layers.md) continue. On return, position follows the moving authored target at the current scene time. Interrupting a move uses the actual interpolated position as the next starting point.
- Fitting, crop, source masks, border and rotation continue to apply. Fitted content can occupy less than its target rectangle. A new position can reveal underlying layers. Existing locks, hidden layouts, zero authored opacity and clean-only exclusions cannot be bypassed. Audio-only layers have no controls.
- A desktop handoff preserves committed placements, including the previous group. The saved scene, the editor preview and a prepared successor remain unchanged. Re-entering the same scene starts a new visit with the authored layout.

## Validation and audit

The desk binds a draft to the session, scene visit, standby generation, placement revision and opacity revision. The worker rejects an entire group if it contains duplicate layer and canvas pairs, an out-of-bounds rectangle, an unchanged target or an unavailable view. Standby or a conflicting transition before application cancels the group. The history records numeric targets, programme samples, duration and outcome. No image path, device handle or text content is added to the event.

## Local regression

Use matching packaged workers and a fresh PowerShell session. Adjust the FFmpeg directory if needed. For a local build run `cargo xtask package-portable` in a fresh target directory and point the test at its worker.

```powershell
cargo test --workspace --locked -- live_placement linked_placement scene_levels::placement::
$env:FFMPEG_BIN = (Resolve-Path target/interop/tools/ffmpeg/ffmpeg-9.0.2-essentials_build/bin).Path
$env:ORANGE_TEST_PROGRAM_WORKER = (Resolve-Path target/portable-0.2.185-move-fade/orange-media-worker.exe).Path
$env:ORANGE_TEST_MEDIA_WORKER = $env:ORANGE_TEST_PROGRAM_WORKER
$env:ORANGE_OUTPUT_TEST_HOME = (New-Item -ItemType Directory -Path (Join-Path $env:TEMP ([guid]::NewGuid()))).FullName
$env:LOCALAPPDATA = $env:ORANGE_OUTPUT_TEST_HOME
cargo test --workspace --locked --test interop -- linked_placement live_placement_batch_matches_masked_frames_and_clean_audio moves_presenter_between_sides_on_both_canvases_without_a_restart --ignored --test-threads=1 --nocapture
cargo test --workspace --locked --bin orange-streaming -- linked_placement on_air_layout_confirm_cancel_and_undo_survive_reconnection room_placement_stays_local_until_review_and_resets_both_targets --ignored --test-threads=1 --nocapture
```

The output test uses two loopback RTMP receivers and one clean MP4 at both 25 and 30 fps. It checks every frame at known interior points, omits points near resampled edges, checks a source-relative blackout and an excluded graphic, and verifies packet timing and audio energy. The UI exercises check cancellation, approval, handoff, reversal and separate landscape and portrait targets. A separate test moves built-in 2D, GLB and VRM presenters to opposite sides of the public picture and the clean recording, swaps sides, then restores the authored layout. It checks renderer continuity and the required VRM credit during the stable intervals. Physical cameras, real platforms, sustained load and native Mac operation still need separate checks.
