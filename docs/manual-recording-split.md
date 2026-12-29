# Split a recording during a show

Orange Streaming 0.2.169 adds **新建录像分段** in the independent studio and Windows room controls. Use it to start a separate file for the next chapter of a recording. It works while recording alone or publishing at the same time. It keeps the recording run, selected canvas, existing mix, stream connections, monitor and instant replay buffer in place.

For a different storage location use [换目录续录](recording-relocation.md). It starts a new segment in a checked folder and keeps later files there until the run ends or the location changes again.

## Make a split

1. Start an FLV or MP4 recording. Wait until the recorder has written both audio and video and has recent video progress.
2. Choose **新建录像分段**. With rolling retention, review the number of retained files and choose **确认滚动分段**. Each additional file can bring the oldest complete file closer to permanent deletion. You can [keep individual files](rolling-retention.md) before splitting on Windows. Choose **返回** to leave the policy and recording unchanged.
3. While **等待下一个关键帧分段** is visible, the current file continues to receive media. Choose **取消分段** to withdraw the request. A pause, stop or source disconnect also clears a request still waiting for a keyframe.
4. The first suitable keyframe admitted after the request starts the next file. During **正在切换录像文件并保存上一段**, the recorder has committed to the boundary. It can still be writing delayed audio into the preceding file. Wait for **已保存第 … 段** or check the completed file in session history before copying it. If the recorder reports a fault, follow [the recovery procedure](studio-output.md#推流中更换录像目录).

There is no guarantee of an exact wall-clock cut. For an external RTMP source, the upstream encoder controls the keyframe interval. Mark an exact moment with a [bookmark](recording-bookmarks.md). Bookmarks remain associated with the active file at the time of marking. Rolling retention can expire a bookmarked file. A [pause](recording-boundaries.md) intentionally omits media until recording resumes.

## Behavior under load

The [request](../crates/program/src/recording/split.rs) carries the displayed recording run, part number, revision and retention setting. The worker checks the session envelope too. A stale request cannot split a replacement run. The controls hide the action when an older worker supplies no split status.

The [recorder](../apps/media-worker/src/recording/split.rs) tags one future keyframe during admission. Packets already queued cannot satisfy the request. The [writer](../apps/media-worker/src/recording/writer.rs) compares the tag with the active sequence. An automatic boundary that reached the queue first wins and consumes the request without another rotation. The recording clock, normal segment limit and [audio handling](recording-boundaries.md) remain in effect.

The writer starts the next file at the selected video keyframe and continues routing late AAC packets by timestamp. It reports completion after closing the preceding file successfully. Failure to open or write the new file follows the existing recording fault path. The split action does not pause the programme or request a new network connection.

## Reproduce on Windows

Use a dedicated PowerShell session in the workspace root, the current portable build and local FFmpeg tools. This creates a disposable profile with synthetic media and loopback receivers.

```powershell
cargo test --locked --workspace --bins -- recording::tests::split:: production::record_split::
$env:FFMPEG_BIN = (Resolve-Path target/interop/tools/ffmpeg/ffmpeg-9.0.2-essentials_build/bin).Path
$env:ORANGE_TEST_PROGRAM_WORKER = (Resolve-Path target/portable-0.2.177/orange-media-worker.exe).Path
$env:ORANGE_TEST_MEDIA_WORKER = $env:ORANGE_TEST_PROGRAM_WORKER
$env:ORANGE_OUTPUT_TEST_HOME = (New-Item -ItemType Directory -Path (Join-Path $env:TEMP ([guid]::NewGuid().ToString()))).FullName
$env:LOCALAPPDATA = $env:ORANGE_OUTPUT_TEST_HOME
cargo test --locked --workspace --test interop -- manual_split:: --ignored --test-threads=1 --nocapture
cargo test --locked --workspace --bin orange-streaming -- operator_splits_the_current_recording windows_room_splits_only_the_recorder --ignored --test-threads=1 --nocapture
cargo test --profile packaging --locked -p orange-media-worker --bin orange-media-worker -- live_faults_are_isolated_and_recording_can_resume --ignored --test-threads=1 --nocapture
```

Use the optimized packaging profile for the storage test. It runs both video encoders inside the test process. An unoptimized build may produce too few packets during the injected 3.5-second stall to exercise the recorder's 192-packet limit.

The [media exercise](../apps/media-worker/tests/interop/manual_split.rs) compares the ordered AVC and AAC payload hashes on both sides of two joins with an uninterrupted receiver. It checks independently decoded frames, keyframe starts, audio timing, journal events and bookmark paths. A separate input sends a three-second keyframe interval. The [desktop exercise](../apps/desktop/src/production/tests/publish.rs) operates the recording-only control by pointer. The [Windows room exercise](../apps/desktop/src/relay/recording.rs) drives the room control with two local senders, rejects a stale second request and decodes both MP4 files and both receiver files. The [storage fixture](../apps/media-worker/src/recording/tests/pressure.rs) injects stalls, a low free-space reading and partial writes. See the [measurements](progress.md) for scope and pending tests.
