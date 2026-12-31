# Rectangular source masks

Orange Streaming 0.2.123 can cover part of a window, display, camera feed, still image or local MP4. For example, cover the account strip above a software demonstration while keeping the rest of the window visible. The setting belongs to the scene layer. Both canvases use the same source coordinates.

For an immediate change on a running programme, [cover a fixed output rectangle](output-masks.md). That rectangle stays in place when a source moves. A source mask follows its layer.

**Original files remain readable.** The mask replaces pixels during composition. Scene bundles, room packages, backups and team downloads can contain the entire original file, including material outside a crop or under a mask. Check the final recording before sharing it. Avoid sending the original or a portable package if the recipient should not see that content.

To share just the design without the original files or wording, export an [asset-free layout](asset-free-layouts.md). Review the mask positions again after filling each slot.

[Crop the visible source](source-cropping.md) to frame it. Existing exclusions keep their original source coordinates. Check the masks again on both layouts after changing the crop.

When [reusing layers](layer-reuse.md), check the summary for inherited masks. A mask missing from the destination may need to cover all pages of a copied slideshow. Selecting the original mask owner too can preserve the individual page boundaries.

## In the studio or a Windows room

1. Select an unlocked source in the draft. Expand **局部遮挡**. If something private is already on air, use the emergency standby control first. Editing a draft does not change the live programme or anything already sent.
2. Choose **在画布框选**. Drag inside the orange outline of the selected source. Release to apply one rectangle. The outline excludes letterboxing. The tool uses the actual composition, so another layer can obscure the area you are trying to select. Check the layer number first. Press Escape or **取消框选** to cancel.
3. Use **重新框选** to redraw a region. The old mask stays in place until the replacement is committed. Alternatively, edit the four numbers in thousandths of the original source. **遮挡上沿** covers the top 12 percent. **遮挡全部** covers the full source. A layer can own up to eight rectangles. Undo, redo and layer locking apply.
4. Check landscape and portrait with the expected content. Rehearse any movement or scene changes. Play a test recording and check both sides of a transition. A dissolve can still show the outgoing scene, so prepare both scenes before publishing. Take the saved scene only after checking it.
5. After changing a device, replacing a file, moving content or resizing a window, check the result again. Dragging a selection on an animated layer pauses draft motion. It does not pause video playback or stop capture.

See the [Windows guide](../packaging/windows/studio.md#遮挡来源中的局部区域) for the same workflow in Chinese.

On a [slideshow layer](slideshows.md), local masks cover every page. An inherited mask follows the matching image. Select a page number and inspect each aspect ratio after changing the order or replacing an original. Copying an inherited mask into the slideshow makes it apply across the whole set.

For a window, display or camera, [lock the reviewed capture size](native-capture.md#lock-the-reviewed-capture-size) to block a different delivered size before the delay queue. This leaves the need to check moving content and layout changes at the same resolution.

## Repeated sources and limits

- If multiple layers in the current scene reference the same image or video file, all those views use the union of their masks. Different trims do not change file identity. For a capture, this applies to enabled layers bound to the same target. The same camera can have different frame rates or size limits.
- A shared region can disappear if its owner is removed or changed. For captures, hiding the owner on both canvases or unbinding the target also changes which masks apply. Use **把同源遮挡也保存到本层** to keep a local copy if all regions fit. A copied mask stays until explicitly removed from its new owner.
- Capture identities remain local. After a transfer, bind the devices again and verify the masks. A display containing a window is a separate source from the window itself. A different scene, a separate copy with different file content or an external RTMP relay needs its own treatment.
- Regions track source coordinates. They do not follow people, moving text, notifications or a page that scrolls. Keep a margin around the area. Compression and scaling can spread colours across edges. Separate subtitles, graphics and audio remain independent. A blacked-out capture still uses the device and retains its [loss protection](native-capture.md).

## How it works

The optional `masks` array is stored on each layer. This example covers the top-left part of a source. The minimum width and height are 10 thousandths. All rectangles must fit within the source. Use 0.2.123 or newer on receiving editors and workers.

```json
{
  "masks": [
    { "x": 0, "y": 0, "w": 300, "h": 120 }
  ]
}
```

The editor converts a preview drag through the fitted output rectangle, orientation and crop back into source coordinates. The [compositor](../crates/program/src/scene/render/blackout.rs) rounds each exclusion outwards and includes a one-pixel margin at the decoded source resolution. It builds two small lookup tables alongside the existing horizontal and vertical sample maps. Overlapping regions combine without copying or rewriting shared source images. Changes in resolution, aspect fit or [motion](layer-motion.md) rebuild the maps. Excluded samples supply opaque black instead of the source colour and alpha. Layout opacity, borders, rounded corners and later overlays still apply.

## Reproduce the checks

```powershell
cargo test --workspace --locked
$env:FFMPEG_BIN = (Resolve-Path target/interop/tools/ffmpeg/ffmpeg-9.0.2-essentials_build/bin).Path
$env:ORANGE_TEST_PROGRAM_WORKER = (Resolve-Path target/portable-0.2.188/orange-media-worker.exe).Path
$env:ORANGE_TEST_MEDIA_WORKER = $env:ORANGE_TEST_PROGRAM_WORKER
cargo test --locked --workspace --test interop -- effects::blackout:: --ignored --test-threads=1 --nocapture
cargo test --locked --workspace --bin orange-streaming -- a_verified_local_video_provides_the_first_frame_on_both_canvases --ignored --test-threads=1 --nocapture
```

[Core tests](../crates/program/src/scene/privacy/tests.rs) exercise simulated capture frames, mirror and rotation combinations, letterboxing, resize, overlapping masks, the full scene limit and source identity. [Desktop tests](../apps/desktop/src/relay/scenes/tests.rs) use actual editor controls, a temporary image library and a room database. The [native output test](../apps/media-worker/tests/interop/blackout.rs) generates a red marker and a changing public patch, imports a portable MP4 scene, checks the preflight warning, rejects an invalid take and dissolves into a flipped layout. One view owns the mask and a second view references the same original. FFmpeg decodes both receivers and a separate MP4 and counts marker pixels in every reduced analysis frame. The synthetic test cannot establish coverage of arbitrary real-world content. Physical device and platform verification remain separate.
