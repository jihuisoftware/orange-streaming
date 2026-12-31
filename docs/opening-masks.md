# Apply programme masks from the first frame

Set up opaque black rectangles before a local scene show. The independent studio and Windows room can start with different masks for landscape and portrait. They apply to live video and [clean recordings](clean-recording.md), including a recording started before any streaming destination is enabled.

**Rehearse with harmless content first.** A mask stays at a fixed position on the output. It cannot follow a window that moves or changes size. The editor, original files, required credits and emergency standby material are outside its scope. Check each composition and recording separately. Use [opening input protection](opening-inputs.md) for entire capture groups or microphones.

## Prepare the layout

1. Choose a local scene and configure recording or streaming. Open **开场局部遮挡** before checking the show. Choose **横屏开场** or **竖屏开场**. The guide uses the current ready scene draft for that orientation. A grey diagram appears when that draft is unavailable.
2. Drag on the guide or select a preset. Adjust width, height, left and top in thousandths of the canvas. A rectangle must be at least 1% wide and 1% high. Leave room around moving content.
3. The orange outline is a draft. Click **加入开场遮挡** to commit it. To use the same proportions on both canvases, select **同时加入另一画幅** and **加入两幅开场遮挡**. Check the numbered rectangles. Use **移除开场第 1 处…** and confirm to delete one rectangle on the selected canvas.
4. Check the summary and run preflight. A masked canvas must have a configured recording or streaming route. If an output is missing, configure it or explicitly remove its masks. In the studio, changing an applied opening rectangle invalidates the previous launch confirmation. A Windows room checks the frozen request again on launch.
5. Start the programme. Check the actual [output monitor](output-monitoring.md), including any clean copy. The worker applies these masks before the first encoded programme picture. Use [live mask controls](output-masks.md) to add or release regions during the show. Each live release needs a separate confirmation.

Live changes affect only that show. They leave the next opening selection unchanged. Check the setup again after a room change or restart. The selection is kept in the open setup window and is excluded from scene files and stored room profiles.

## Save and reuse

- Choose **另存开场遮挡方案…** before launch or **另存当前遮挡方案…** in the live controls. Save to a new file. Only applied rectangles are included. The orange outline, captions, source names, device bindings, pictures, stream keys and audio locks are excluded.
- Before a later launch choose **载入遮挡方案…**. Examine the diagram and exact coordinates. Existing rectangles are black. New rectangles are orange. **确认合并到开场** preserves the previous protection, adds new rectangles and ignores exact duplicates. Cancelling leaves the existing layout intact. A pending file does not change preflight or output.
- Try **演示遮挡示例** or download [ScreenDemo.orange-masks](../assets/templates/ScreenDemo.orange-masks). This masks the left quarter of landscape and right quarter of portrait. Configure both outputs or remove the unneeded rectangle before preflight.
- A version 1 `.orange-masks` file is UTF-8 JSON, at most 8 KiB, with at most eight rectangles on each canvas. Invalid coordinates, unknown fields and duplicate entries within the file are rejected. If either canvas would overflow on merge, neither canvas changes. Files are never overwritten.

## Reproduce

Run `cargo test --workspace --locked -- opening_masks opening_inputs`. The packaged exercise uses an isolated profile, a matching worker, FFmpeg and local RTMP receivers as described in [output monitoring](output-monitoring.md).

```sh
cargo test --workspace --locked --bin orange-streaming -- opening_masks_protect_the_first_picture --ignored --nocapture --test-threads=1
```

Run the additional filter `opening_masks_cover_reserved_destinations` to check a recording that starts before its two reserved routes are enabled.

The 25 fps trial reviews an example before merging. The 30 fps trial sets the two sides separately. Both check sample zero, the first decoded frame, controller handoff, a transition, an overlaid card, independent releases and a clean MP4.
