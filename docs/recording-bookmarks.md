# Live recording bookmarks

Orange Streaming 0.2.128 can mark a moment during a local recording and reopen the corresponding file after the show. Use this for an audience question, product demonstration or a section that needs review. It works in the independent studio and Windows room controls, including local recordings of an external RTMP input.

To save footage across ordinary segment boundaries, enable [instant replay](instant-replay.md) in advance. F4 saves an independent MP4. F5 continues to record a position and an optional note.

## Mark a moment

1. Start local recording. Keep the recording controls open. The button appears when the writer has a recent video picture.
2. Choose **精彩**, **互动**, **商品** or **待复查**. A single-line note is optional and limited to 60 characters. Avoid personal or account information. Both the note and the recording reference belong to local session history. A backup of that database includes the notes.
3. Press **F5** with the application focused, or click **标记高光**. While typing, use the button. The shortcut ignores modifiers and held-key repeats. Wait for the numbered **已保存** confirmation. A pending request shows **正在保存**. Check the last acknowledgement before retrying a delayed request.
4. Continue recording. The writer can change files during automatic segmentation, pause and resume, or start a separate run after recording stops. Each bookmark includes its own run, part and time relative to the beginning of that file.

A bookmark records a position. It creates no video file and never protects media from rolling deletion. On Windows you can [keep a specific file](rolling-retention.md) from the recording controls. Disable rolling retention before starting if you need every segment. A saved mark can outlive a deleted file or a recording that failed to finalize.

## Find and export

1. End the show and refresh **场次与录像** in the independent studio or **场次记录** in a Windows room. Open **高光标记**. Search by note, filter by category and page through the newest entries first.
2. Choose how much time to include before and after the mark. The defaults are 15 seconds before and 5 seconds after. The controls allow 0–300 and 1–300 seconds respectively. The selection stops at the boundaries of that file.
3. Choose **定位并选取片段** for a complete MP4. For a recorded FLV, make an MP4 review copy from its segment row, refresh the session and choose **定位副本**. An interrupted file needs [recovery](studio-output.md#查看场次检查录像与恢复) first. A recovered copy may end before the marked position. A missing file or size mismatch prevents a marked seek.
4. The player opens paused and muted. The vertical tick shows the mark. **返回标记** returns to it and **恢复标记选区** restores the original selection. Use **检查可导出范围** and verify that the [actual highlight interval](recording-highlights.md) contains the mark. If the first decodable keyframe is too late, move to the preceding keyframe and check again. Then preview and explicitly save a separate MP4.

The original recording mix is included in the exported clip. Muting review affects only playback. See the [Windows guide](../packaging/windows/studio.md#录制中标记高光).

## Timing and persistence

- The [recording writer](../apps/media-worker/src/recording/writer.rs) tracks the furthest video presentation time accepted in the active file. MP4 uses the muxer's 90 kHz video timestamps and signed composition offsets, rounded upward to milliseconds. FLV uses the file-relative decode timestamp plus the signed AVC composition offset. Late audio for a previous segment cannot advance the current mark. With reordered video the time can lead the last decoded packet.
- The authenticated worker receives `mark_recording` with the expected session and a [request](../crates/sessions/src/marks.rs) containing the run, part, revision, last observed video time, category and optional note. Only the worker chooses the file and final timestamp. New requests are rejected when the file changes, the video clock stalls for three seconds, the observed time is in the future or more than three seconds behind, or the mark revision has changed. A pause, disconnect or stop blocks new marks until the writer has a new active file.
- The [controller](../apps/media-worker/src/recording/marks.rs) allows one pending mark and up to 4096 accepted requests per session. The bounded history queue never waits for disk on the media path. Queue acceptance and SQLite commit are separate. Only the post-commit receipt produces a saved status. The current status omits the note. Diagnostic exports omit bookmark data.
- Session history adds a local table when opening an older database. Marks are linked by session and original recording path. The archive offers only associated MP4 copies. A file size check cannot identify a replacement of identical length. Always review the picture and audio before sharing.
- This is the video time at the writer when the worker handles the request. Display latency, a slow recorder and remote playback delay can all shift the moment an operator intended to capture. Leave enough context on both sides.

## Local regression

Use a Windows workspace with FFmpeg and FFprobe on the path. Set the fixture directory to a new location. The second integration test reads the disposable session created by the first one.

```powershell
cargo test --locked --workspace --lib -- marks::
cargo test --locked --workspace --bin orange-media-worker -- recording::marks:: recording::tests::bookmarks_
cargo test --locked --workspace --bin orange-streaming -- history::marks::
cargo xtask package-portable
$env:ORANGE_TEST_PROGRAM_WORKER = (Resolve-Path target/portable-0.2.176/orange-media-worker.exe).Path
$env:ORANGE_TEST_BOOKMARK_DIR = (New-Item -ItemType Directory -Path "target/bookmarks-$([guid]::NewGuid())").FullName
cargo test --locked --workspace --test interop -- recording::bookmarks:: recording::mp4::external_avc_muxes_stereo_44100_and_preserves_composition_offsets recording::mp4::rolling_mp4_expires_only_its_own_segments_and_keeps_stream_continuous --ignored --test-threads=1 --nocapture
cargo test --locked --workspace --bin orange-streaming -- history::review::highlight::tests::archive_marks_open_the_correct_recording_and_build_a_muted_selection --ignored --exact --test-threads=1 --nocapture
```

The [recording test](../apps/media-worker/tests/interop/bookmarks.rs) compares the marks with independently demuxed timestamps and checks a converted FLV. The [desktop test](../apps/desktop/src/history/review/highlight/tests.rs) exercises filtering, muted native playback, range selection and export to a new file. Separate tests cover loopback RTMP reconnects with B pictures, rolling expiry, incomplete writes and recovery. Physical devices, platform playback delay and native macOS operation require separate verification.
