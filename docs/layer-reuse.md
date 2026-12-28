# Reuse layers in a room

Orange Streaming 0.2.150 can copy layers between scenes in a room or duplicate them in the current scene. For example, place a product video on the left of the landscape canvas, duplicate it, crop the second view to a detail, then stack the two views vertically in portrait. Both can use the same local media file.

## Make a copy

1. Select the destination scene in the independent studio or Windows room. Click **复用图层** next to the scene name. The picker starts with the current layer selected. For another scene, choose it from **来源场景**.
2. Check the required layers. The list starts with the top layer. **全选图层** includes hidden and locked layers. Changing the source clears the selection and any local binding choices.
3. Review the landscape and portrait diagrams. Grey outlines show existing positions and orange outlines show additions with their proposed IDs. These are starting rectangles. They omit audio-only and hidden layers. The diagrams use geometry alone, so browsing another scene does not open its devices or decode its files.
4. Check the capture, audio and mask options below. Click **加入当前草稿** to add the whole selection above the existing stack. The source stacking order wins regardless of the order of your clicks. **取消复用图层** or Escape discards the pending selection.
5. Inspect the actual picture and sound. The top new layer is selected. Use [placement](canvas-editing.md) and [source cropping](source-cropping.md) to adjust individual copies. Undo or redo the group in one step. While the picker is open the editor blocks a manual take. After saving, preload and take the scene when ready.

The [Windows guide](../packaging/windows/studio.md#复用场景中的图层) follows the Chinese controls. Each copy has its own ID, layer settings, motion, masks and independent layouts. Later edits to one layer do not rewrite another layer's settings. Immutable media and image references are reused. The destination keeps its scene ID, background and test signal audio setting. Room settings, output routes and existing bookings are outside the copy.

## What to check

**Capture.** A copied window, display or camera starts unbound by default. For each existing binding that you want to keep, select **沿用本机绑定**. Adding a visible bound layer can start preview immediately. Missing or stale sources still require a fresh selection. Capture identities stay in memory and do not travel in a saved scene or package. The camera format, source delay and standby policy belong to the copied layer. Clear all preview bindings to release them, including any in edit history.

**Sound.** Each media layer keeps its sends and volume by default. Select **新增素材关闭推流、录像和监听声音** to turn off all three sends for the new layers. This leaves the old layers' routes intact. A hidden picture can still have audio. The mixer counts the first eligible copy of the same file and trimmed range once on each bus. Different trim ranges can both play. Check the mixer and monitor after copying.

**Masks.** A copied picture may depend on [exclusions](source-masks.md) from another layer. The editor retains effective protection when only part of a group is selected. It carries missing rectangles onto the new layer. Existing references to the same input in the destination can also gain coverage. Review the summary and the preview, including the clean recording.

A slideshow's own masks cover every page. If an omitted layer supplied a mask for just one page, carrying it onto the slideshow can extend that mask to all pages. The summary flags this case. Select the original mask owner too to keep per-page coverage where possible. Check the result again if you remove a mask owner later. Original media remains readable in an exported package.

**Capacity.** The [copy operation](../crates/program/src/scene/reuse.rs) validates the proposed destination as a unit. It preserves the existing limits of 12 layers, 24 slideshow pages per scene and eight owned masks per layer. All avatar layers in one scene must use the same character version. If validation fails, adjust the selection. The draft remains unchanged.

## Local verification

Run the normal suite and the [two-output exercise](../apps/desktop/src/production/tests/layer_reuse.rs) on Windows with the project FFmpeg tools. Use a new disposable output profile. The test needs no camera, public account, speech engine or model.

```powershell
cargo test --locked --workspace
cargo xtask package-portable
$env:FFMPEG_BIN = (Resolve-Path target/interop/tools/ffmpeg/ffmpeg-9.0.2-essentials_build/bin).Path
$env:ORANGE_TEST_MEDIA_WORKER = (Resolve-Path target/portable-0.2.166/orange-media-worker.exe).Path
$env:ORANGE_OUTPUT_TEST_HOME = (New-Item -ItemType Directory -Path (Join-Path $env:TEMP ([guid]::NewGuid()))).FullName
cargo test --locked --workspace --bin orange-streaming -- layer_reuse_keeps_masks_and_audio_when_a_source_appears_twice --ignored --test-threads=1 --nocapture
```

The fixture begins with a single MP4 on air. Pointer input selects two different views and a clean-recording exclusion from another scene. The source mask owner is deliberately omitted. The fixture checks private review, a single save, a scene package round trip, a preloaded take, separate layouts, mask coverage, connection continuity and decoded audio levels before and after the cut. Capture binding tests use synthetic identities. Camera sharing, device loss and native Mac operation still need physical checks.
