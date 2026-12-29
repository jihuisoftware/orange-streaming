# Keep a file during rolling recording

Orange Streaming 0.2.170 lets a Windows operator keep the current recording segment or an earlier segment still in the rolling window. It works in the independent studio and the Windows room console. A kept MP4 or FLV remains in its original directory, with the same picture and audio. The action never creates a second video file.

After a [folder change](recording-relocation.md), the rolling limit still counts eligible files across the entire recording run, including those in earlier folders. Protect any needed segments before switching.

## Before recording

Windows keeps all files by default. If you opt into rolling recording, choose the number of recent completed segments to retain. The limit applies to unprotected files. Keeping a file adds to the space required. With a limit of two and three kept segments, allow for five completed files, the active file and any file still being finalized. The preflight estimate cannot predict future keep requests.

Choose the normal keep-all setting if you need an archive of the whole show. Automatic file expiry in rolling mode is permanent. The macOS recorder retains the existing keep-all behavior.

## During the show

1. Open the recording controls. Check the displayed part number and elapsed time. **保留本段** keeps the current file, including media still to be written into it.
2. Use **保留第 … 段** to protect an earlier file. Expand **其他可保留分段** for more entries. You can also protect a completed file while the recorder is paused.
3. Check **额外保留** and the last protected part number. The action is permanent for this recording run. If another controller has already kept that part or cleanup has claimed it, the old request fails. Refresh before trying a different part.
4. Use [manual split](manual-recording-split.md) to end the current chapter at the next keyframe. A [bookmark](recording-bookmarks.md) saves a position only. It does not change retention. [Instant replay](instant-replay.md) saves a separate copy from its buffer.

A kept file still needs a successful final write. A recording error or unexpected shutdown can leave it incomplete. Check the recording status before using the file. Protection only excludes a file from the recorder's rolling cleanup. It cannot prevent external deletion or storage failure.

## Local history and privacy

The recorder makes the retention decision first. A separate asynchronous update registers the association in SQLite. **正在登记到场次记录** means that update is pending. If the update fails, the recorder still keeps the file. Check the recording directory directly when the history warning appears. The history and bookmark views display **已保留** for confirmed files. History uses the file sequence across the session. The live console numbers files within each recording run.

An older local database gains a separate table when opened. Older files have no keep association. Files stay in place when another recording starts. The new recording starts with its own policy and count. Diagnostics include a boolean `kept` flag, with no path, bookmark note or filename.

## Concurrency and checks

The [control message](../crates/program/src/recording/retention.rs) identifies the run, part and configured limit. The command envelope identifies the session. The worker supplies file paths from its own [list of candidates](../apps/media-worker/src/recording/retention.rs). It arbitrates the keep request and expiry under one lock. Whichever operation removes the part from the list first wins. The [writer](../apps/media-worker/src/recording/writer.rs) can delete only the original open Windows file handle for a selected victim. It performs disk operations outside the progress lock.

Use a dedicated PowerShell session, local FFmpeg tools and the matching portable build. The temporary profile must be empty. The tests use loopback listeners and synthetic inputs.

```powershell
cargo test --workspace --locked --lib --bins -- retention::
$env:FFMPEG_BIN = (Resolve-Path target/interop/tools/ffmpeg/ffmpeg-9.0.2-essentials_build/bin).Path
$env:ORANGE_TEST_PROGRAM_WORKER = (Resolve-Path target/portable-0.2.179/orange-media-worker.exe).Path
$env:ORANGE_TEST_MEDIA_WORKER = $env:ORANGE_TEST_PROGRAM_WORKER
$env:ORANGE_OUTPUT_TEST_HOME = (New-Item -ItemType Directory -Path (Join-Path $env:TEMP ([guid]::NewGuid().ToString()))).FullName
$env:LOCALAPPDATA = $env:ORANGE_OUTPUT_TEST_HOME
cargo test --workspace --locked --test interop -- keep_open_and_closed_files_across_expiry_and_a_new_run --ignored --test-threads=1 --nocapture
cargo test --workspace --locked --bin orange-streaming -- studio_keep_button_excludes_the_active_file windows_room_keeps_a_closed_part --ignored --test-threads=1 --nocapture
```

The [receiver test](../apps/media-worker/tests/interop/retention.rs) checks two recording runs on one connection, opening and closing files, a new run with the same part numbers, an unrelated file, stale commands, journal privacy and independent decoding. Separate pointer tests exercise the [studio](../apps/desktop/src/production/tests/publish.rs) and [room console](../apps/desktop/src/relay/recording.rs). See the [development log](progress.md) for measured results and pending physical tests.
