# Live media cues

Use **播出素材** in the independent studio or a Windows room running a local scene. The [Windows operator guide](../packaging/windows/studio.md#定位播出中的素材) uses the Chinese interface labels.

A cue lets you prepare one file position without interrupting the programme. For example, if a demonstration needs to be repeated, stage the original time of the demonstration and keep the current picture and music on air while the decoder reads ahead. Operators can record locally to practise the procedure.

## Prepare and confirm

1. Find the layer number and file type in **播出素材**. The regular transport controls act immediately. They pause, resume, restart, repeat, mute, set volume or change sends on the live player.
2. Choose **定位播出素材…** on an unlocked MP4, WAV, MP3 or M4A layer. Enter the original time, for example `00:01:05.500`, or drag the slider. **入点** selects the saved in point. **当前位置** copies the current position. The five-second buttons stop at the first or last selectable millisecond.
3. Choose **准备定位**. The programme keeps running. A single decoder prepares the selected position off air. If the source is unavailable or preparation takes more than 15 seconds, the original player remains in place. **放弃已准备的定位** cancels a pending or ready position.
4. Check the layer number and original time on the confirmation panel. A ready position lasts for 90 seconds. **确认定位并播放** starts playback there. **确认定位并暂停** holds the selected picture and silences this file. **继续** plays its held block first. Verify the result on the [output monitor](output-monitoring.md).
5. A prepared cue belongs to this session and visit. Reopening a background session can recover a ready position. Standby, a scene change or a change to any live file transport invalidates it. The operator must prepare a new position after such a change.

## What changes on air

The selected layer switches on the next eligible programme frame. Landscape, portrait and the clean view sample that same player. Every output keeps its existing crop, masks, [picture level](live-layers.md) and recording exclusions. Adjusting a hidden video can still change audible sound. The time field refers to the original file. The counter in the transport row measures elapsed time within the [excerpt](media-trim.md).

The worker keeps the live volume, mute, repeat and [audio destinations](sound-desk.md). It drops the old position's delayed audio for just that source. A configured delay can leave a short gap before the new sound arrives. Other layers keep their clocks. A confirmed jump is a cut and can produce an audible discontinuity where the two positions meet.

- The selected time may include the in point and must precede the out point and physical file end. Timestamps are entered in milliseconds. Source frame rate, media timestamps and native decoding determine the visible picture.
- [Subtitles](media-subtitles.md) follow the original time. [Media fades](media-fades.md) use the elapsed time in the saved range. Repeat returns to the original in point after the first partial pass.
- A prepared position leaves automatic changes untouched. A confirmed jump changes the time remaining for a media-end take or [playlist ending](playlist-end.md). Holding playback suspends that deadline. An automatic take or emergency cover on the same frame wins.
- [Draft navigation](media-seek.md) uses a separate player. Neither workflow writes a new starting position to the scene file. A new take still follows the normal scene transition rules for shared media.

## Worker and history

The [worker](../apps/media-worker/src/scenes/media_cue.rs) validates the authenticated session, scene version, standby generation, media revision and cue revision. A request supplies a layer ID and time. The file identity comes from the live scene. The [staged decoder](../crates/capture/src/player/cue.rs) checks the selected first block before activation. A cancelled native read must finish before another preparation starts.

The `media_cue` snapshot reports preparation, readiness, expiry and the last outcome. Acknowledgement queues a request. Use the applied outcome and programme sample to locate the change. Session export includes the layer, numeric revisions, original milliseconds, outcome and programme time in 48 kHz samples. The event omits source paths, hashes, user text, audio and pictures. An applied receipt describes the local programme. Viewer delivery requires separate verification.

## Local regression

Use a Windows x64 development host with the project FFmpeg test tools. The tests use isolated profiles, synthetic media and loopback receivers.

```powershell
cargo test --locked --workspace -- media_cue
cargo xtask package-portable
$env:FFMPEG_BIN = (Resolve-Path target/interop/tools/ffmpeg/ffmpeg-9.0.2-essentials_build/bin).Path
$env:ORANGE_TEST_PROGRAM_WORKER = (Resolve-Path target/portable-0.2.143/orange-media-worker.exe).Path
$env:ORANGE_TEST_MEDIA_WORKER = $env:ORANGE_TEST_PROGRAM_WORKER
$env:ORANGE_OUTPUT_TEST_HOME = (New-Item -ItemType Directory -Path (Join-Path $env:TEMP ([guid]::NewGuid()))).FullName
cargo test --locked --workspace --test interop -- media_cue:: --ignored --test-threads=1 --nocapture
cargo test --locked --workspace --bin orange-streaming -- media_cue_buttons_recover_a_prepared_position_and_retime_a_media_end_take --ignored --test-threads=1 --nocapture
```

The [output tests](../apps/media-worker/tests/interop/media_cue.rs) check both orientations and clean recording at 25 and 30 fps, mask coverage, tone levels, routes, held pictures, a partial loop and stale commands. The [desktop test](../apps/desktop/src/production/tests/media_cue.rs) reopens a prepared cue, holds one millisecond before the out point and confirms another position during an armed media-end take. Physical devices, live accounts, long runs and native Mac operation remain separate acceptance work.
