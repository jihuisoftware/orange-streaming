# Native playlist checks

Run the [shared script](../tools/test-support/playlist-checks.sh) from the workspace root with a packaged media worker built from the same sources. Use Git Bash on Windows or a POSIX shell on macOS. Supply a fresh absolute output directory for each group.

```sh
# Set ORANGE_TEST_MEDIA_WORKER to the absolute path of the packaged executable.
export ORANGE_TEST_MEDIA_WORKER
sh tools/test-support/playlist-checks.sh controls "$PWD/target/playlist-controls"

# For this group set FFMPEG_BIN to the directory containing both tools.
export FFMPEG_BIN
sh tools/test-support/playlist-checks.sh receivers "$PWD/target/playlist-receivers"
```

- **Controls** runs seven cases with no FFmpeg installation required. The cases cover the colour, slide and [corner zoom](corner-zooms.md) tours, operator commands, a full 32-entry list and two ways to end the last hold. The script requires the zoom timing report and both control files.
- **Receivers** runs four cases with nine sets of measurements. A landscape receiver, a portrait receiver and the local MP4 must agree on the programme timing. Scheduled starts, operator holds and [live timing edits](live-hold-timing.md) each run at 25 and 30 fps. The timing edit case measures 4, 2 and 3 seconds on all three outputs after extending one visit and shortening another. The trimmed ending also runs at 30 fps with recording-only audio to check that neither sender leaks the tone.
- The extended two-pass media test still uses [the packet audit](../tools/test-support/scene-playlist.mjs). See [studio output](studio-output.md) for the full rehearsal.

The script compares Cargo's ignored test inventory against all three groups and checks the pass count. Each run writes `inventory.txt` and `tests.log`. A missing tool, omitted test or missing report fails the corresponding check. The local worker and receivers use synthetic media and loopback addresses. No platform account or input device is needed.

## Independent Mac receiver tools

The [native workflow](../.github/workflows/native.yml) runs the system media checks before looking for the independent decoders. The [tool check](../tools/test-support/mac-receiver-tools.sh) accepts an existing FFmpeg and FFprobe directory after checking RTMP, AVC, AAC, PCM, scaled RGB output and frame selection with a repository PNG. To check a local installation without installing anything, run `sh tools/test-support/mac-receiver-tools.sh --check /absolute/path/to/bin`.

If the hosted Mac lacks those tools, the job downloads the pinned [FFmpeg 9.1 source](https://ffmpeg.org/releases/ffmpeg-9.1.tar.xz), checks its SHA-256 before extraction and builds the receiver tools under the runner's temporary directory. The minimal build uses system zlib for PNG decoding and excludes documentation and the player. It checks the generated component list for the [FFmpeg muxer and demuxer names](https://github.com/FFmpeg/FFmpeg/blob/master/libavformat/allformats.c) and the [PNG decoder dependencies](https://github.com/FFmpeg/FFmpeg/blob/master/configure). A failed check records the setup phase in the workflow annotations. The step has a 15-minute limit. A download, checksum, compile or capability failure fails the job. No FFmpeg binary enters the application bundle. Both playlist and timer receiver groups are still required.

## Session and recording deadlines

Run the [timer script](../tools/test-support/timer-checks.sh) with the packaged worker and fresh absolute directories. The local group runs cancellation, idle expiry, input reconnection and pause without external decoders. The receiver group requires Node, FFmpeg and FFprobe. It covers ending an unattended show, starting and stopping a recording during a live show, a fixed time window and three late-input scenarios. The script checks the complete ignored test inventory and rejects missing or unassigned cases.

The [packet check](../tools/test-support/end-timer.mjs) decodes the unattended recording and both RTMP captures. It checks the first keyframe, dimensions, continuous timestamps, audible tone and final packet counts. The landscape H.264 packets must match the recording byte for byte. Both receivers must match its AAC packets. The portrait view uses a separate video encoder. Windows also runs the full check on cancellation, pause and external relay files.

```sh
export ORANGE_TEST_MEDIA_WORKER
sh tools/test-support/timer-checks.sh local "$PWD/target/timer-local"
export FFMPEG_BIN
node tools/test-support/native-check.mjs timers sh tools/test-support/timer-checks.sh receivers "$PWD/target/timer-receivers"
```

Mac packaging runs the local group before FFmpeg provisioning. The optional loopback build and the hosted receiver step run the second group after tool discovery. A third argument selects a Cargo target for a native build.

## Packaging and automation

The default [Mac build](../packaging/macos/build.sh) runs controls. Set `ORANGE_TEST_STUDIO_LOOPBACK=1` with Node, FFmpeg and FFprobe available to include receivers and the extended audit. The build passes its Rust target as the script's third argument to reuse the native build directory.

[Native CI](../.github/workflows/native.yml) requires both groups on Windows x64, Apple silicon and Intel Mac. The receiver step runs separately so that a missing decoder can be distinguished from an app build failure. On macOS the native audio, storage and relay checks run before FFmpeg setup so a slow package build cannot prevent them from running. Pushes keep the current run and the newest waiting revision. Use a manual run to check a particular revision independently.

Check each job's commit and conclusion before recording acceptance. Local Windows results leave native Mac, real-device and platform trials open.

## Investigate a native check

A failed single-file playlist assertion reports sealed and total parts, encoder events, recording faults, output skips, queue lag and lost journal events. These counts help distinguish segment changes from an unfinished file. They do not identify the cause on their own. Paths and event text stay local.

The [static AVC trial](static-encoding.md) decodes two rate profiles on each Mac runner. Each timed, held or retimed playlist also records how many frame replies reused static pictures and how many lanes reported hardware encoding. A value of −1 means the worker could not identify both lanes. Compare these observations with deadline misses. A successful codec trial alone does not establish uninterrupted network delivery.

The [native check runner](../tools/test-support/native-check.mjs) annotates failed app, playlist, timer and storage checks in GitHub Actions. Start with the run's commit, job and stage. A Rust failure can also link to the file and line that raised it. An annotation identifies where the check stopped. Use the full job log to establish the cause. Only fixed stage names, workspace source locations and selected measurements go into generated annotations. The normal log still contains the original tool output.

For a failed receiver check, the annotation can also report signed AAC start and end errors in samples or video gap counters. The encoder numbers are maxima over the active lanes. A missing output counter appears as −1. The message excludes raw assertion text, paths outside the source tree and run data such as destination addresses.

The runner preserves failing process exits. It also rejects incomplete evidence after a successful exit.

- **Timer receivers** requires seven distinct results. On failure, check the named case and the last measured file or receiver for that case. The two cadence errors are maximum absolute video and audio packet interval errors in microseconds. A positive end gap means video outlasted audio. To repeat just the packet check, run `node tools/test-support/end-timer.mjs "$PWD/target/timer-receivers" --detached`.
- **Playlist receivers** requires nine distinct receipts. Both frame rates need a scheduled start, an operator hold, a live timing adjustment and a trimmed ending. The recording-only 30 fps case must keep the live tone silent. The success notice reports the largest scheduled trigger delay.
- **Windows storage** requires both the reserve and locked rollover cases. Run it after compiling other targets. The reserve test starts with 12 MiB of headroom above its artificial threshold, then uses at most 32 MiB of temporary padding on a volume with at least 1 GiB free. Other writes during startup can use up that margin before the test applies pressure. Record that failure and rerun on a quiet volume.
- **Mac storage** requires an actual ENOSPC result from the bounded disk image and a valid recording isolation report. The reserve may stop the writer before the padding reaches the end of the image. Leave the image checks intact. Never substitute a host directory.
- Both storage jobs require a matching platform, architecture and version, zero retries, sealed parts and passing sync measurements for both receivers and the restarted recording. The success notices include the worst of the three P95 readings.

Run from the checkout root after setting the worker and tool paths described above. Use new output directories for each run. For the Windows storage test, set `ORANGE_TEST_PROGRAM_WORKER` to the absolute path of the same packaged worker.

```sh
node --test tools/test-support/native-check.test.mjs
node tools/test-support/native-check.mjs receivers sh tools/test-support/playlist-checks.sh receivers "$PWD/target/receiver-review"
node tools/test-support/native-check.mjs windows-storage cargo test --locked -p orange-media-worker --test interop recording::storage_volume:: -- --ignored --nocapture --test-threads=1
```

The local Mac packaging command remains `sh packaging/macos/build.sh`. To reproduce the hosted app check with the same diagnostics, run `node tools/test-support/native-check.mjs app sh packaging/macos/build.sh` on a Mac.
