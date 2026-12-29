# Recall a recent scene for preview

A presenter alternates between a camera and a screen demonstration. After switching to the screen, the operator can prepare the camera layout again without searching a long list of scene names. The feature works in the independent studio and local Windows scene rooms. It also works during recording without a streaming destination.

## Return to a previous layout

1. Make a normal take from A to B. Once both programme layouts have completed the switch, open **最近播过的场景** near the transition controls. The most recently replaced scene is first.
2. Check the scene name, ID, version and time. The clock shows when that version completed its take, measured from the start of the programme. It can differ from the elapsed time in a recording. The list displays up to six different scene IDs. It excludes the active scene. Repeating the current scene leaves earlier choices in place.
3. Look for the capture count. Opening the list does not request any device. Clicking **找回预览 #1** selects the matching local draft and can start normal preview of a camera, screen or window. The editor saves that preview selection in the same way as the [scene overview](scene-overview.md).
4. Check the live preview, privacy masks, audio and source availability. Use **预载预览素材** if needed. If another scene is already preloaded, verify the slot or cancel it before preparing this one.
5. Use the existing take button or press F9 to put the layout on air. F9 is suspended while the recent list is open, including the frame where it closes. Scheduled takes and playlists continue. Use their own controls to change or cancel them.

The list selects a layout. It cannot rewind live input, recover an overwritten draft, restore temporary on-air edits or seek a video back to the playhead from a previous visit. Normal switching rules still apply to shared playing media. For recorded footage see [instant replay](instant-replay.md).

## A changed draft

If the local scene is missing, edited or bound to a different live source, its shortcut is unavailable. Check the current scene in the editor. The shortcut never substitutes a scene with a matching title. Finish any edit, save or file transfer before selecting a recent scene. A matching draft can still need a new device check or missing media repair.

The [worker](../apps/media-worker/src/scenes.rs) updates the list at the same point it commits the programme version. Loading, failed takes and incomplete transitions do not advance it. A desk that reconnects to the same local worker can use the list. A new show starts empty. The list contains scene IDs, versions, sample positions and [fingerprints](../crates/program/src/scene/recall.rs) of the base layouts and active capture bindings. It contains no thumbnails, device handles, window titles, source frames or audio. The worker omits the list from room monitoring and supervised scene snapshots. Existing scene files and playlist formats are unchanged.

## Windows regression

Use a dedicated PowerShell session and a matching portable package. The tests create local receivers and temporary recordings. No platform account, avatar or model is required.

```powershell
cargo test --locked -p orange-program -p orange-streaming -p orange-media-worker -- recall:: transition_reserves_one_version
$env:FFMPEG_BIN = (Resolve-Path target/interop/tools/ffmpeg/ffmpeg-9.0.2-essentials_build/bin).Path
$env:ORANGE_TEST_PROGRAM_WORKER = (Resolve-Path target/portable-0.2.174-scene-recall/orange-media-worker.exe).Path
$env:ORANGE_TEST_MEDIA_WORKER = $env:ORANGE_TEST_PROGRAM_WORKER
$env:ORANGE_OUTPUT_TEST_HOME = (New-Item -ItemType Directory -Path (Join-Path $env:TEMP ([guid]::NewGuid().ToString()))).FullName
$env:LOCALAPPDATA = $env:ORANGE_OUTPUT_TEST_HOME
cargo test --locked -p orange-streaming --bin orange-streaming -- studio_recall_stays_in_preview_until_explicit_return windows_recall_after_reopen_uses_only_verified_saved_layouts --ignored --test-threads=1 --nocapture
```

The [studio test](../apps/desktop/src/production/tests/board.rs) selects a layout from the overview and recalls its predecessor. The [Windows room test](../apps/desktop/src/relay/switching/tests.rs) recreates the operator controls, rejects a modified scene with the same ID, then recalls and preloads the matching one. Each test checks that both destinations keep their connections and the recording stays in one file. FFmpeg decodes every frame of both receiver files and the MP4. The expected red, blue and red intervals use the programme sample positions and each output's own origin.
