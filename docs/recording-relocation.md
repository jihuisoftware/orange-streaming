# Change recording folders during a show

Orange Streaming 0.2.176 can start the next segment in another directory without stopping the recording. This works for local FLV and fragmented MP4, including recording-only sessions, simultaneous streaming and direct external RTMP input. The control is available in the independent studio and the Windows room console when the connected worker supports it.

## Switch to a new location

1. While recording is healthy, choose **换目录续录…**. Allow enough space on the current drive for the next keyframe and the previous file's final audio and index. A second directory on the same volume shares its free space.
2. Select an existing local directory. The desktop checks the reserve and writes, flushes and removes a small probe in the background. Compare the original and new paths. A normal timed rotation in the same directory can finish during selection. The confirmation targets the current segment shown.
3. If rolling retention is enabled, review the limit. It applies across all directories in the run. The next split may permanently expire an older file in the original directory. [Keep important segments](rolling-retention.md) before switching.
4. Click **确认换目录续录** within 30 seconds of the probe. Click **取消换目录** to discard the candidate. Before keyframe admission, **取消分段** can withdraw a submitted request. Pause, stop and input loss also cancel a request still waiting for a keyframe.
5. Wait for **已换目录续录**. The next file begins at the first eligible keyframe admitted after the request. An external encoder controls that wait. Older audio may still be draining into the preceding file. Keep the drives connected until writing and any rolling retention work have finished.

The change applies to this run. Existing files stay at their recorded paths. The selected view, container, canvas, audio routing, segment duration, disk reserve and retention policy remain in effect. Subsequent automatic splits, resumed recording and newly saved [instant replays](instant-replay.md) use the new location. An earlier replay save already in flight keeps its original location, including a [delayed cut](replay-postroll.md) still waiting for further packets. The normal controls for starting a new run remain separate.

## Plan a one-time move

After the directory probe, select a condition and choose **确认自动换目录**. The default **下个关键帧** keeps the immediate behaviour. The recording worker owns the plan, so it can execute after closing the desk for background recording.

- **按已录时长** waits for another 2 to 86,400 seconds of written recording progress from the accepted request. Normal part rotation does not restart the interval. A slow writer or an upstream encoder with infrequent keyframes can delay the move.
- **按剩余空间** watches the source volume. Set the extra margin from 64 to 65,536 MiB. With a 128 MiB reserve and a 1,024 MiB margin, a reading at or below 1,152 MiB triggers the move. Select another drive with more free space than the threshold. Unknown space cannot arm this mode. If space becomes unknown while waiting, the normal reserve policy still applies.

The worker admits the next eligible keyframe after it observes the condition. **取消自动换目录** is available until that admission. Pause, stop or input loss cancels an unclaimed plan. Ordinary periodic cuts preserve it. Only one split or directory move can be pending. A new recording run needs a new plan.

The writer compares the resolved destination with the path approved during the probe. It rechecks available space before starting the new file. With the low-space condition, a target at or below the threshold is refused. An unsuccessful attempt does not retry automatically. Inspect the active directory and the session history before trying again. Both conditions depend on a working source drive. Leave enough room to wait for a keyframe and seal the previous part. To prepare for an unexpected error instead, use the backup option below.

## Arm a backup directory

During a healthy recording, choose **换目录续录…**, select a writable folder and wait for the probe. Choose **写盘故障时** and **确认启用备用目录**. Look for **已启用备用目录**. Choose **取消备用目录** to withdraw the approval while the original recording is healthy. Use a different physical drive whenever possible. Two folders on a full volume will both fail the space check.

This is a one-time fallback. The live worker keeps the approval across normal segment boundaries and while the desktop is detached. Pausing, stopping or losing the source cancels an untriggered plan. A replacement run needs new approval. Only one split or folder plan can be pending at a time.

- The writer can switch after an open, write or finalization error, a full volume or a failed reserve check. A drive that stops responding may fill the bounded queue before it reports an error. A queue overflow, encoder failure or invalid media stops recording without attempting the backup.
- **Expect a gap.** The writer seals surviving segments when possible. It skips queued pictures and needs a newly admitted keyframe with both codec headers. An external relay depends on the upstream keyframe interval. The first matching audio packet confirms recovery. Closing the show or reaching the recording deadline before then can leave the attempt incomplete.
- The writer checks the resolved backup path and disk space again before creating a file. If either check fails, inspect the error and start a new recording manually. The worker never alternates between folders on its own.
- On recovery, the same recording run, orientation, container, clean view, mix, segment interval and stop timer continue. Neither publisher needs a new connection. The monitoring epoch changes. A pending replay that is still collecting media is discarded and the replay buffer switches off. Re-enable it after recovery if needed.
- Rolling cleanup leaves all remaining files on the affected volume alone. The same limit applies afresh to files in the backup directory. Check the original files and free space afterwards. A damaged part can sometimes be saved as a [recovered copy](recovery.md).
- The desk keeps a warning with the resumed part number. Hover for the original storage error. Session history records approval, the original fault and whether recording resumed. An incomplete original part still needs inspection even after a successful recovery.

## Check a storage interruption

A generated programme asks the encoder serving the recorder for one new keyframe. If recording has a separate clean view, only that encoder receives the request. The other orientation and unrelated outputs keep their existing schedule. An encoder can defer a request. An external RTMP input always waits for the upstream publisher's own keyframe. No video is invented to fill the gap.

The studio and Windows room controls show whether the recorder is waiting for a keyframe or matching audio. If the backup reaches another segment or codec boundary without receiving usable audio, recording stops. The incomplete file stays available for inspection. Audio belonging to a later segment cannot mark the first one recovered.

Open **场次历史** and find **备用录像**. The exported `recording_recovery` entry contains the same measurements, with no destination paths.

| Measurement | Interpretation |
| --- | --- |
| `requested_idr` | The recorder asked the local encoder to supply a keyframe. This field cannot prove the encoder honoured the request. |
| `keyframe_ms` | Elapsed time from detecting the storage fault to accepting a new keyframe with both headers. An attempt can fail before that point. |
| `elapsed_ms` | Time from detection to writing matching audio on the backup or to failure. This includes any wait for the previous writer to close surviving files. |
| `discarded_video` | Video packets the recorder skipped while clearing its old queue or waiting for a new keyframe. The packet that caused the original error is excluded. |
| `video_interval_ms` | Difference between the last video decode timestamp processed on the original drive and the first one written on the backup. This includes a normal frame interval. Backward timestamps without a plausible wrap are omitted. |

A successful recovery has a `resumed_part`. A failed attempt has a `failure` code. The original storage fault is recorded separately in `cause`. Check the affected files before estimating how much video was lost. A failure during finalization may affect an earlier part too.

## Failure handling

The [recorder](../apps/media-worker/src/recording/split.rs) checks session, run, part, split revision and rolling policy. Another split or a stale confirmation cannot redirect a replacement recording. For an immediate manual move, an earlier scheduled boundary in the queue may win. Check the resulting directory before retrying.

The [writer](../apps/media-worker/src/recording/writer.rs) rechecks the target and disk reserve at the boundary. It writes the new file's headers and first keyframe before switching. If the new path is missing, aliases the current directory, fails its space check or cannot accept the initial write, the writer keeps the old destination and processes the same keyframe there. Normal time and codec boundaries continue to apply. A failed attempt can leave an incomplete file in the new location. Use the completed segments in history for playback.

This is a planned change while the recording is healthy. A stalled or full original drive can still cause a fault before the switch. A later failure on the new disk also follows the [normal recording fault procedure](studio-output.md#推流中更换录像目录). Disk operations stay on the recorder thread. Its bounded queue can terminate recording on a prolonged stall. Network publishing has its own queues.

## Windows regression

Use the matching local package, FFmpeg and a fresh PowerShell session. The checks exercise two local directories and synthetic media. They do not disconnect a physical drive or fill the system disk.

```powershell
cargo test --locked -p orange-media-worker --bin orange-media-worker -- recording::
cargo test --locked -p orange-streaming --bin orange-streaming -- record_move::
$env:FFMPEG_BIN = (Resolve-Path target/interop/tools/ffmpeg/ffmpeg-9.0.2-essentials_build/bin).Path
$env:ORANGE_TEST_PROGRAM_WORKER = (Resolve-Path target/portable-0.2.182/orange-media-worker.exe).Path
$env:ORANGE_TEST_MEDIA_WORKER = $env:ORANGE_TEST_PROGRAM_WORKER
$env:ORANGE_OUTPUT_TEST_HOME = (New-Item -ItemType Directory -Path (Join-Path $env:TEMP ([guid]::NewGuid().ToString()))).FullName
$env:LOCALAPPDATA = $env:ORANGE_OUTPUT_TEST_HOME
cargo test --workspace --locked -- storage_fault
cargo test --locked -p orange-media-worker --test interop -- storage_fault_moves_one_run_to_a_preapproved_folder external_backup_waits_for_the_real_idr_and_accounts_for_skipped_pictures --ignored --test-threads=1 --nocapture
cargo test --locked -p orange-media-worker --test interop -- directory_change_preserves_stream_packets_and_bookmarks external_directory_change_waits_for_the_next_upstream_keyframe timed_external_move_uses_an_upstream_keyframe timed_move_preserves_stream_packets_and_bookmarks instant_replay_tracks_a_directory_change_without_resetting_the_buffer --ignored --test-threads=1 --nocapture
cargo test --locked -p orange-streaming --bin orange-streaming -- studio_recovers_a_recording_in_the_background_after_storage_fault studio_changes_directory_during_recording_only windows_room_changes_directory_while_both_outputs_continue windows_room_plans_one_timed_recording_move studio_arms_and_cancels_low_space_then_moves_while_detached --ignored --test-threads=1 --nocapture
```

The [backup test](../apps/media-worker/tests/interop/storage_volume/automatic.rs) locks the duration field of one disposable MP4 on Windows, then checks native playback, recovery of the original, both RTMP receivers and the continuing countdown. A separate studio test detaches the desk before the same type of error. No host disk is filled by these backup tests.

The [packet comparisons](../apps/media-worker/tests/interop/manual_split.rs) cover a folder change followed by a normal split, bookmarks and the interval between audio packets at both joins. The [replay checks](../apps/media-worker/tests/interop/instant.rs) verify that the recording mix stays separate from the stream and that saved clips use the new directory. The desktop tests supply a directory at the file-picker boundary, run the actual probe and click the confirmation. [Writer tests](../apps/media-worker/src/recording/tests/split/relocate.rs) exercise late audio, stale requests, cancellation, failure of the first write, rolling deletion and pause with resume. The [reserve test](../apps/media-worker/src/recording/writer/rollover.rs) supplies deterministic free-space readings. See the [development log](progress.md) for results.
