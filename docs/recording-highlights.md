# Recording highlights

For a single frame, [save the selected picture as a full-size PNG](recording-stills.md).

Orange Streaming 0.2.127 can save part of a completed recording as a new MP4. The default export keeps the original compressed samples. The 0.2.191 preview also offers a silent copy. During a show, [trim a saved instant replay](instant-replay.md#review-a-saved-replay-during-the-show) directly in its muted preview. No new encoder, upload, platform connection or external application is needed for export.

To find a moment you flagged while recording, open [live recording bookmarks](recording-bookmarks.md) in the session archive. The selection is clamped to the original segment. Check that the actual keyframe range still includes the bookmark.

You can also use [instant replay](instant-replay.md) to save a recent passage during recording, then open that MP4 in the archive for a closer edit.

## From playback to a separate file

1. In **场次与录像** or **场次记录**, choose **回放录像** on a completed Orange MP4. For an interrupted file, first [save a recovery copy](studio-output.md#查看场次检查录像与恢复). For an Orange FLV, first create an MP4 review copy. Work within a single segment.
2. Open **导出高光片段…**. Playback pauses and sound turns off. Seek, then choose **当前设为起点** and **当前设为终点**. You can also edit the millisecond timecodes directly, set the end to the end of the file or choose the preceding 15, 30 or 60 seconds. The line below the slider shows the requested interval.
3. Choose **检查可导出范围**. Review the actual interval, frame count and media payload size. The new file also needs space for the container and index. With widely spaced keyframes the first picture can be noticeably later than the mark. **前移到上个关键帧** explicitly expands the request and requires a new check. Review the additional footage before saving.
4. Use **定位实际起点**, **定位最后一帧** or **静音试看选段** to review the selection at playback resolution. The muted preview uses the original recording and pauses at the last selected picture. It creates no clip on disk.
5. Choose **确认另存 MP4…** to keep the original audio, or select **导出静音副本** and choose **确认另存静音 MP4…** to remove it. Supply a new filename. **回放新片段** opens the saved file. Check the original sound, captions and visible details before sharing. Muting playback or changing its volume does not remove audio from an export.

The export is independent of the session archive and rolling retention. The original recording stays in place. You can import the result as a [local media layer](media-trim.md). See the [Windows instructions](../packaging/windows/studio.md#导出高光片段).

## Silent copies

Use the silent option when the recording includes private commentary or a separate music mix. It replaces every retained audio access unit with a silent AAC-LC frame. The channel count, rate, timestamps and packet durations stay in place for media playback. The application copies the video without re-encoding. Visible captions, private video layers and details behind hidden overlays remain in the file. Previewing an excerpt or changing the local player volume has no effect on this choice.

## Cut points and timing

- Requests use an inclusive start and an exclusive end on the recording timeline. The [selection code](../crates/program/src/recording/recovery/clip.rs) checks the Orange fragmented MP4 header, sample runs and complete seek index. The first picture must be an H.264 IDR within the requested interval. The encoder's random access flag is checked against the actual NAL units.
- Selection follows decode order and tests display time including the signed composition offset. It stops at the first picture that would extend past the end. A later B picture could depend on that excluded reference. Consequently the visual end can move inward. Files with negative or inconsistent starting presentation times, duplicate or reversed decode timestamps, or no usable keyframe are rejected.
- Audio uses only complete AAC-LC packets within the retained display interval. This can leave a short gap at either end. A packet contains 1024 samples, about 21.3 ms at 48 kHz. The original audio rate and channel count are kept. Packet cuts do not isolate speech and cannot remove information already present inside a retained frame or packet.
- The first video decode timestamp becomes zero. The [muxer](../crates/program/src/recording/mp4.rs) keeps native sample durations and composition offsets. Reordered footage may have a short delay before the first displayed frame. Audio is rebased against the same origin to within one audio tick. The desktop shows millisecond timecodes. Reports retain 90 kHz video ticks and native audio samples.
- Each check holds a read handle, tracks file size and modification time, and keeps at most one million selected packet descriptors. Shorten the range if it exceeds that limit. Export reads the selected payloads into a bounded fragment writer. It verifies the completed temporary file, syncs it and publishes it under a new name. Cancellation is cooperative up to publication. Closing the review requests cancellation of outstanding work. A completed export stays on disk.

## Local regression

From the workspace root on Windows, put FFmpeg and FFprobe on the path for the independent checks. The following tests generate synthetic recordings in a new temporary directory. Use a fresh directory each time.

```powershell
cargo test --locked --workspace --lib -- recording::recovery
cargo test --locked --workspace --bin orange-streaming -- history::review::
cargo xtask package-portable
$env:ORANGE_TEST_PROGRAM_WORKER = (Resolve-Path target/portable-0.2.191/orange-media-worker.exe).Path
$env:ORANGE_TEST_HIGHLIGHT_DIR = (New-Item -ItemType Directory -Path "target/highlights-$([guid]::NewGuid())").FullName
cargo test --locked --workspace --test interop -- recording::mp4::highlight:: recording::mp4::external_avc_muxes_stereo_44100_and_preserves_composition_offsets --ignored --test-threads=1 --nocapture
cargo test --locked --workspace --bin orange-streaming -- history::review::highlight::tests::export_from_review_marks_and_reopen_in_the_native_player --ignored --exact --test-threads=1 --nocapture
```

The [media fixture](../apps/media-worker/tests/interop/highlight.rs) checks the original export against an independent demux, compares the video hashes and packet clocks of the silent copy and decodes every sample to verify zero amplitude. It also decodes the files and reopens the local test cuts as scene media. A separate local RTMP fixture checks reordered H.264 and 44.1 kHz stereo. The [desktop test](../apps/desktop/src/history/review/highlight/tests.rs) uses the review controls, supplies a new filename at the file picker boundary and verifies native playback and seeking. These tests do not exercise a physical slow disk, power loss, real platform traffic, native file picker behavior or native Mac playback.
