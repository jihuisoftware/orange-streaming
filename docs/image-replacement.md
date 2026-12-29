# Replace an image across a room

Use **批量换图…** in the scene editor to update a product photo, corner logo or repeated slide. It edits the current room's draft. Other rooms, exported bundles and the programme already on air keep their original images.

1. Select an image layer or a slideshow and open **批量换图…**. Choose the original image by scene, layer and page. The list groups identical file contents, even when the original filenames differ. A repeat on another page counts separately.
2. Tick the occurrences to change. **仅选当前场景** limits the selection to the current preview scene. **选中全部未锁定引用** includes hidden copies across the room. Locked rows remain read-only. Check the counts, mask and clean recording badges.
3. Choose a local PNG or JPEG with **选择新图片…**, or pick a different existing image under **使用房间图片**. A locked layer can supply an image without being edited. A file from disk is held in memory until confirmation.
4. Select **预览此处**, then **检查并预览换图**. The editor checks all changed scenes and shows the selected one before and after in both orientations. Select another occurrence to inspect it and run the check again. The still preview uses the selected slideshow page and starting positions. Device, video and presenter layers use placeholders. Hidden layers stay hidden.
5. Inspect crops, placement and [source masks](source-masks.md) on the new content. **确认应用换图** saves all selected occurrences in one draft edit. **撤销** and **重做** operate on that edit together. The original file stays in the library. **取消换图** or Escape discards an unconfirmed selection.
6. Check the normal moving preview before taking it live. Manual takes are blocked while reviewing. An on-air copy continues using its original assets until a take. A saved draft can still be used by later cues.

## Checks before saving

Each layer keeps its ID, placement, effects, visibility, clean recording setting and motion. [Slide order and durations](slideshows.md) stay the same. A replacement with different proportions can change the visual crop.

Masks can come from a hidden or locked copy. The editor checks every image occurrence in an affected scene, including those outside the selection. If changing the image would add or remove inherited mask rectangles, the whole edit is refused. Select the related copies together or leave that scene out. Review sensitive areas yourself because the rectangles cannot follow objects inside a different photograph.

A missing original may leave the before preview blank. You can still repair the references when all images needed by the changed scenes load after replacement. The usual image and scene limits apply. Large room checks read one scene at a time. No camera, capture source or decoder for video is opened by the comparison.

## Local regression

From the workspace root, run the ordinary tests with Cargo. For the receiver test, set `FFMPEG_BIN` to the directory containing FFmpeg and FFprobe, point both `ORANGE_TEST_PROGRAM_WORKER` and `ORANGE_TEST_MEDIA_WORKER` at the packaged media worker and use a disposable test profile for `ORANGE_OUTPUT_TEST_HOME` and `LOCALAPPDATA`.

```powershell
cargo test --locked -p orange-program -- reuse::replace::
cargo test --locked --bin orange-streaming -- scenes::replace::
cargo test --locked --bin orange-streaming -- reviewed_room_image_swap_waits_for_take_and_keeps_masks --ignored --nocapture --test-threads=1
```

The receiver test runs a single edit covering two still layers and two slideshow pages. It checks the early take guard, transfers a saved scene to an empty library, then verifies both local RTMP receivers and an independent clean recording at 25 and 30 fps. It uses generated images and loopback receivers. Device, public platform and macOS runtime acceptance remain separate.
