# Save a recording frame as a PNG

To capture the next frame while a show is running, see [live programme stills](live-stills.md).

Use a frame from an archived recording for a cover, a highlight or a still layer in a later show. This is a local operation. Nothing is posted to a platform.

1. In **场次与录像** or **场次记录**, open **回放录像** on a finished Orange MP4. For an FLV recording, save an MP4 review copy first. For an interrupted recording, use a completed recovery copy. An active instant replay has no still export control.
2. Seek near the moment and choose **逐帧对齐音画**. Playback pauses and sound stops. Select the upper band of the timeline or use **上一帧** and **下一帧**. **前移 1 秒** and **后移 1 秒** move the inspection window. The audio marker does not select a picture.
3. On Windows, leave **本机节目色彩（BT.601）** off to use system colors. If a locally generated recording has a color shift, try enabling it. Orange encodes local programmes with limited-range BT.601. Some HD files lack matrix metadata, so a native decoder can use different colors. The override applies only to the full-size still and requires native NV12 support. Keep the default for external relays. The regular player and alignment thumbnails always use system colors.
4. Choose **查看原帧并另存 PNG…**. Check the timestamp and pixel dimensions. Hover over the image to inspect details. The saved frame contains everything visible in the recording, including any captions, private messages or unmasked areas in a clean recording. Check these before sharing.
5. Choose **确认另存 PNG…** and a new local filename ending in `.png`. Existing files are preserved. The picture uses the decoded video dimensions, including portrait orientation. It contains no playback controls, waveform, audio or alignment marks. **返回逐帧查看** keeps your selection and marks.
6. To use the picture in a show, add the saved PNG as an image layer in a draft and check both orientations before taking it live. To save motion instead, [export a highlight](recording-highlights.md).

The player seeks to the same window and checks the exact presentation timestamp and preview pixels before showing the full frame. It refuses to substitute a nearby keyframe. Reopen the recording if the file has changed. Saving uses the reviewed pixels and a temporary file in the selected directory. The original recording, recording index and saved room stay unchanged.

## Local checks

Run `cargo test --workspace --locked --bin orange-streaming -- history::review`. The ignored `local_recording_review` test uses a disposable studio directory and the matching media worker. It selects adjacent frames on either side of a flash, writes both PNGs, decodes them and rechecks the marks. Run `node tools/test-support/recording-review.mjs <review-folder>` with FFmpeg and FFprobe available for an independent comparison. The check keeps only numeric results in the report. The test pictures are disposable. Use the separate `portrait_recording_still_review` test and the `portrait-review` folder for the 30 fps portrait case.
