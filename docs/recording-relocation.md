# Change recording folders during a show

Orange Streaming 0.2.176 can start the next segment in another directory without stopping the recording. This works for local FLV and fragmented MP4, including recording-only sessions, simultaneous streaming and direct external RTMP input. The control is available in the independent studio and the Windows room console when the connected worker supports it.

## Switch to a new location

1. While recording is healthy, choose **换目录续录…**. Allow enough space on the current drive for the next keyframe and the previous file's final audio and index. A second directory on the same volume shares its free space.
2. Select an existing local directory. The desktop checks the reserve and writes, flushes and removes a small probe in the background. Compare the original and new paths. A normal timed rotation in the same directory can finish during selection. The confirmation targets the current segment shown.
3. If rolling retention is enabled, review the limit. It applies across all directories in the run. The next split may permanently expire an older file in the original directory. [Keep important segments](rolling-retention.md) before switching.
4. Click **确认换目录续录** within 30 seconds of the probe. Click **取消换目录** to discard the candidate. Before keyframe admission, **取消分段** can withdraw a submitted request. Pause, stop and input loss also cancel a request still waiting for a keyframe.
5. Wait for **已换目录续录**. The next file begins at the first eligible keyframe admitted after the request. An external encoder controls that wait. Older audio may still be draining into the preceding file. Keep the drives connected until writing and any rolling retention work have finished.

The change applies to this run. Existing files stay at their recorded paths. The selected view, container, canvas, audio routing, segment duration, disk reserve and retention policy remain in effect. Subsequent automatic splits, resumed recording and newly saved [instant replays](instant-replay.md) use the new location. An earlier replay save already in flight keeps its original location. The normal controls for starting a new run remain separate.

## Failure handling

The [recorder](../apps/media-worker/src/recording/split.rs) checks session, run, part, split revision and rolling policy. Another split or a stale confirmation cannot redirect a replacement recording. A scheduled boundary already in the queue may win. Check the resulting directory before retrying.

The [writer](../apps/media-worker/src/recording/writer.rs) rechecks the target and disk reserve at the boundary. It writes the new file's headers and first keyframe before switching. If the new path is missing, aliases the current directory, fails its space check or cannot accept the initial write, the writer keeps the old destination and processes the same keyframe there. Normal time and codec boundaries continue to apply. A failed attempt can leave an incomplete file in the new location. Use the completed segments in history for playback.

This is a planned change while the recording is healthy. A stalled or full original drive can still cause a fault before the switch. A later failure on the new disk also follows the [normal recording fault procedure](studio-output.md#推流中更换录像目录). Disk operations stay on the recorder thread. Its bounded queue can terminate recording on a prolonged stall. Network publishing has its own queues.

## Windows regression

Use the matching local package, FFmpeg and a fresh PowerShell session. The checks exercise two local directories and synthetic media. They do not disconnect a physical drive or fill the system disk.

```powershell
cargo test --locked -p orange-media-worker --bin orange-media-worker -- recording::
cargo test --locked -p orange-streaming --bin orange-streaming -- record_move::
$env:FFMPEG_BIN = (Resolve-Path target/interop/tools/ffmpeg/ffmpeg-9.0.2-essentials_build/bin).Path
$env:ORANGE_TEST_PROGRAM_WORKER = (Resolve-Path target/portable-0.2.178/orange-media-worker.exe).Path
$env:ORANGE_TEST_MEDIA_WORKER = $env:ORANGE_TEST_PROGRAM_WORKER
$env:ORANGE_OUTPUT_TEST_HOME = (New-Item -ItemType Directory -Path (Join-Path $env:TEMP ([guid]::NewGuid().ToString()))).FullName
$env:LOCALAPPDATA = $env:ORANGE_OUTPUT_TEST_HOME
cargo test --locked -p orange-media-worker --test interop -- directory_change_preserves_stream_packets_and_bookmarks external_directory_change_waits_for_the_next_upstream_keyframe instant_replay_tracks_a_directory_change_without_resetting_the_buffer --ignored --test-threads=1 --nocapture
cargo test --locked -p orange-streaming --bin orange-streaming -- studio_changes_directory_during_recording_only windows_room_changes_directory_while_both_outputs_continue --ignored --test-threads=1 --nocapture
```

The [packet comparisons](../apps/media-worker/tests/interop/manual_split.rs) cover a folder change followed by a normal split, bookmarks and the interval between audio packets at both joins. The [replay checks](../apps/media-worker/tests/interop/instant.rs) verify that the recording mix stays separate from the stream and that saved clips use the new directory. The desktop tests supply a directory at the file-picker boundary, run the actual probe and click the confirmation. [Writer tests](../apps/media-worker/src/recording/tests/split/relocate.rs) exercise late audio, stale requests, cancellation, failure of the first write, rolling deletion and pause with resume. The [reserve test](../apps/media-worker/src/recording/writer/rollover.rs) supplies deterministic free-space readings. See the [development log](progress.md) for results.
