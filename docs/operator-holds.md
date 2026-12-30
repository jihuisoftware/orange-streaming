# Operator holds in a scene playlist

Orange Streaming 0.2.181 adds **等待手动切场** to the independent studio and Windows scene rooms. Use it for a demonstration, a live discussion or a break whose end time is unknown. A local recording is enough to practise.

## Run a three-scene show

1. Under **场景轮播**, add an opener, a demonstration and a closing scene. Give the opener a short fixed duration. On the **demonstration** entry, set **切入后 → 等待手动切场**. Give the closing scene a finite duration or select a non-looping video to play through.
2. Start a local recording. Check the playlist, devices, any [linked cards](scene-cards.md) and the two layouts. Optional controls let you [schedule the first take](timed-playlist.md) and [end the show after the last hold](playlist-end.md). Review each permission before confirming the run.
3. The opener advances automatically. During the demonstration, check **下一项** for the closing scene. The worker can open the next capture source while preparing it. Only the current scene is on air. Playback, linked cards, narration, recording and existing streams continue.
4. Wait for the next item to be ready. Click **确认切入下一项** to leave the demonstration. The release can interrupt the current linked narration. Once the closing scene starts, the normal hold rules apply.
5. For a second run, choose multiple rounds and try closing the controls while keeping the programme running. Reopen the same session. Each visit waits for its own confirmation. The Windows room overview identifies pending manual takes.

## What can end the wait?

- **暂停轮播** disables the release. Click **继续轮播**, then confirm separately. A stale confirmation cannot advance a later visit, even if it uses the same scene. An ordinary early take cannot release a manual hold.
- **停止轮播** keeps the current programme on air and cancels any playlist shutdown. Standby cancels the playlist. Returning to the main programme does not resume the old list.
- A manual hold on the **last** entry applies before returning to the first scene on each repeat. On the final pass the current scene stays on air. Playlist shutdown is unavailable with that ending. An independent session timer or a direct stop can still end the broadcast.

## Save and restore

An `.orange-playlist` file with an operator hold uses format 6 unless it also contains a [corner zoom](corner-zooms.md), which requires format 7 and version 0.2.183 or later. For format 6 the receiving studio, room importer and backup reader need 0.2.181 or later. The writer uses the earliest applicable format once the last operator hold is removed. Starting a restored list always needs review. Files do not contain a live release, a scheduled start or permission to shut down. An older worker cannot start a list containing an operator hold.

## Local checks

Run the default tests with `cargo test --locked --workspace`. For Windows end-to-end checks, use the [packaged workers](windows-beta.md) and set `FFMPEG_BIN` to the directory containing FFmpeg and FFprobe. Use a fresh PowerShell process and disposable profile.

```powershell
$env:ORANGE_TEST_MEDIA_WORKER = (Resolve-Path 'target/portable-0.2.181/orange-media-worker.exe').Path
$env:ORANGE_TEST_PROGRAM_WORKER = $env:ORANGE_TEST_MEDIA_WORKER
$env:ORANGE_OUTPUT_TEST_HOME = (New-Item -ItemType Directory -Path (Join-Path $env:TEMP ([guid]::NewGuid()))).FullName
$env:LOCALAPPDATA = $env:ORANGE_OUTPUT_TEST_HOME
cargo test --locked --workspace --bin orange-streaming -- operator_holds_survive_detachment_and_require_a_fresh_release_each_round room_operator_hold_blocks_an_armed_ending_and_resumes_after_reattach --ignored --test-threads=1 --nocapture
```

The studio test compares decoded frames against the programme clock on two local RTMP receivers and one MP4 at both 25 and 30 fps. The Windows room test checks the overview, stale releases, final shutdown and recording completion. Neither test connects a real platform.
