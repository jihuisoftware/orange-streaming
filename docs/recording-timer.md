# Stop recording while keeping the show live

Use **定时停录** when the recording should end before the broadcast. For example, keep the first 30 minutes of an interview and let the discussion continue live. This countdown belongs to the current recording run. It never starts a recording or enables a publisher.

To skip the beginning of a show, [schedule a recording start](recording-start.md) when no recorder is running. You can add a stop timer once that recording starts.

A [fixed recording window](recording-windows.md) already has a finish time. You can stop that run early. The ordinary stop countdown is unavailable until the window closes.

## Choose the right timer

| Control | What happens at expiry |
| --- | --- |
| **定时停录** | The current recorder stops accepting media and closes its final file. The programme, capture and publishing controls remain active. |
| [定时停推](timed-publishing.md) | The selected publishing routes stop. Recording has its own controls. |
| [本场定时结束](studio-output.md#本场定时结束) | The show ends, including ingest, publishing and recording. |

A recording deadline does not extend a shorter show deadline. If you want to leave the computer unattended and finish all capture, use **本场定时结束**. A configured destination can be disabled or waiting to publish. Reaching the recording deadline can leave a programme running with no active outputs.

## Set or change the time

1. Use matching builds of the independent studio or Windows room console and the local media worker. Start a show with at least one configured publishing destination and a recording. The recorder can be writing, paused or waiting for an external input. A recording-only show can use the whole-show timer. Supervised nodes, previews and workers without this feature do not offer recording deadlines.
2. Expand **定时停录**. Enter 1 second to 999 hours, 59 minutes and 59 seconds or choose a preset. Click **设置停录倒计时**, read the confirmation and choose **确认定时停录**. Leaving the review without confirming makes no change.
3. Check **距单独停录**. To replace the deadline, enter a new duration and select **重设停录时间**. Confirm to count the full new interval from worker acceptance. To remove it, select **取消停录定时** and then **确认取消停录定时**. Check that the countdown disappears.
4. The worker uses a monotonic clock. Waiting for a keyframe, pausing, splitting the file, changing folders and handing the studio to the background do not pause or restart the countdown. If it expires while the relay is idle, later input may still be forwarded. Recording it requires a new recording run.
5. At expiry, wait for the recorder to finish before copying a file. An empty run may have no file. A failed writer still reports its error. Inspect the run in the session history. A new run starts with no recording timer.

## What the result means

A deadline uses elapsed time from acceptance, irrespective of recorded duration or the number of files. A delayed disk can take extra time to close. For generated programmes the worker uses the same [final audio handling](recording-boundaries.md) as a manual recorder stop. Relays retain their original encoded packets. A deadline cannot guarantee that a remote audience receives audio or video.

The desktop discards an old confirmation when the recording run, session or timer revision changes. The worker checks the same identities and rejects edits after the deadline. Diagnostics store `recording_timer` events with the run, revision, time since session start and action. An `elapsed` event records the stop request. Use the file completion flag to verify finalization.

If a command reaches the worker after expiry, the deadline takes priority even when the timer task is still waiting to run. A late manual stop preserves the recorded reason. A resume request cannot reopen that run. An error from a private audio encoder that was still working on an earlier run cannot change the result of a closed file or stop its replacement.

## Reproduce with local signals

Use a disposable profile and a matching packaged worker. These commands use loopback receivers and require FFmpeg and FFprobe.

```powershell
cargo test --locked --workspace --bin orange-media-worker -- recorder_deadline first_packet_after_expiry end_timer::
$env:FFMPEG_BIN = (Resolve-Path target/interop/tools/ffmpeg/ffmpeg-9.0.2-essentials_build/bin).Path
$env:ORANGE_TEST_MEDIA_WORKER = (Resolve-Path target/portable-0.2.188/orange-media-worker.exe).Path
$env:ORANGE_OUTPUT_TEST_HOME = (New-Item -ItemType Directory -Path (Join-Path $env:TEMP ([guid]::NewGuid().ToString()))).FullName
$env:LOCALAPPDATA = $env:ORANGE_OUTPUT_TEST_HOME
cargo test --locked --workspace --bin orange-streaming -- --ignored --nocapture --test-threads=1 production::tests::timed::recording:: windows_room_stops_only_the_current_recording_on_deadline
```

The [studio checks](../apps/desktop/src/production/tests/timed/recording.rs) inspect continuous audio and video timestamps, decode both live outputs and the shorter recording, and check a relay that receives its first stream after the deadline. The [Windows room test](../apps/desktop/src/relay/recording.rs) pauses the recorder before expiry, starts a separate recording afterwards and retries an old command.
