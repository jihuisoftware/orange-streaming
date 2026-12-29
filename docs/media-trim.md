# Selecting part of a video or audio file

Orange Streaming 0.2.114 lets each local MP4, WAV, M4A or MP3 layer play a chosen part of the original. For example, one scene can use a short product demonstration and a second scene can use the closing shot from the same video. Both keep a single reference to the original file.

## Choose an excerpt

1. Add the media in the scene editor. Select its unlocked layer and click **编辑播放区间…**.
2. Enter the original file times in **入点** and **出点**. For a nine-second excerpt, use `00:00:03.000` and `00:00:12.000`. The first time is inclusive. The second is the first time outside the selection. **从头** sets the start to zero, and **到片尾** leaves the end open.
3. Alternatively, [seek in the draft](media-seek.md) or pause **预览素材** on a boundary and choose **用暂停位置设入点** or **用暂停位置设出点**. Continue playing between marks. A paused position comes from the decoded preview. Type the original time to extend a selection beyond its current limits.
4. Review the duration. Click **应用播放区间** to save the selection to the draft and restart local preview at the in point. **取消选段** and Escape discard the pending numbers. **恢复完整素材** clears the selection. Applied changes support undo.
5. Verify the draft and take the saved scene when ready. Editing the draft leaves an existing live scene unchanged. A missing file or out-of-bounds selection blocks the next take.

Changing a range stops local media audition. Replacing the media with different content clears the playback range and any linked [SRT file](media-subtitles.md). The Windows [operator handbook](../packaging/windows/studio.md#设置素材播放区间) covers the same controls.

[Audio and picture fades](media-fades.md) use the in and out points of the excerpt. They do not change its length.

## Loop before applying

Select **循环试播选段** after setting a valid in and out point. The selected preview decoder restarts at the proposed in point and repeats the half-open interval. Try a pause or restart to inspect subtitles and fades. The source file, saved range and repeat switch remain unchanged. The editor stops local speaker audition when the trial starts or ends. Normal monitoring safeguards still apply.

- **停止试播** or **返回草稿预览** restores the saved preview while retaining the proposed timecodes for further edits.
- **取消选段** or Escape discards the pending edit. A changed source, deleted layer or lock invalidates the trial.
- **应用播放区间** commits a changed range and starts a fresh preview at its in point. A trial loop never turns on the saved repeat setting. Undo restores the prior range.

During a trial the draft is ineligible for a manual take. Already scheduled takes and playlists continue with their own scene copies. The [Windows handbook](../packaging/windows/studio.md#应用前循环试播) describes these controls.

A held, decoded picture can be marked even if the following block has not arrived. A new seek without a decoded block still shows a loading indicator. Both cases are covered by the [decoder regression](../crates/capture/src/player.rs).

### Check preview isolation

In a dedicated Windows PowerShell session with the matching portable build and FFmpeg, run the following checks.

```powershell
cargo test --locked -p orange-capture --lib -- pausing_while_waiting_for_the_next_block
cargo test --locked -p orange-streaming --bin orange-streaming -- applying_paused_in_and_out_points applying_a_trial_restarts trial_is_scoped
$env:FFMPEG_BIN = (Resolve-Path target/interop/tools/ffmpeg/ffmpeg-9.0.2-essentials_build/bin).Path
$env:ORANGE_TEST_PROGRAM_WORKER = (Resolve-Path target/portable-0.2.178-excerpt/orange-media-worker.exe).Path
$env:ORANGE_TEST_MEDIA_WORKER = $env:ORANGE_TEST_PROGRAM_WORKER
$env:ORANGE_OUTPUT_TEST_HOME = (New-Item -ItemType Directory -Path (Join-Path $env:TEMP ([guid]::NewGuid().ToString()))).FullName
$env:LOCALAPPDATA = $env:ORANGE_OUTPUT_TEST_HOME
cargo test --locked -p orange-streaming --bin orange-streaming -- loop_unsaved_excerpt_without_changing_programme_or_draft --ignored --test-threads=1 --nocapture
```

The [studio exercise](../apps/desktop/src/production/tests/seeking.rs) selects a one-second green excerpt with a shifted subtitle while a red section is on air. It checks the loop, pause, F9 fence, return to the saved draft and both live connections. FFmpeg checks the landscape and portrait receivers and the recording for any green image or preview tone.

## What follows the edit

| Consumer | Behaviour |
| --- | --- |
| Progress and end triggers | The position and duration refer to the excerpt. The transport also shows original time. A media-end trigger waits while paused, then uses the selected duration and the programme clock. |
| Restart, repeat and last frame | Restart and repeat return to the in point. Turning repeat off lets the current pass finish. Holding the final video frame cannot extend the subtitle or source audio past the selection. |
| Subtitles | Use the original SRT timecodes. A subtitle covering the in point can be visible immediately. The user's timing shift remains in effect. |
| Transition rehearsal | Local poster mode reads the picture at the in point. The same file with two ranges has two poster identities. |
| Live transitions | A progressing decoder can continue across a transition only when file, range and repeat mode match. A different range starts its own decoder. |
| Mixer | Copies of the same file and range contribute at most once to each audio bus. Separate ranges have independent audio. Mute or reroute layers to prevent unwanted overlap. |
| Export and sharing | The complete original and linked subtitle file travel in the scene or room package. The recipient can clear the range. Remove sensitive sections from the source file before importing it if they must stay private. |

[Live media cues](live-media-cues.md) use the same original timecodes. A jump preserves this range for restarts and loops.

The video uses the source picture covering the selected presentation time. Native seek accuracy depends on the source timestamps and local decoder. Inspect the boundary frames and listen to both ends of important edits.

## Format and timing

Each clip can store a `trim` object. The [portable type](../crates/program/src/scene/media/trim.rs) uses unsigned millisecond values. For the example above the object is

```json
{"start_ms": 3000, "end_ms": 12000}
```

Omit `end_ms` to preserve the file's exact remaining duration, including fractional milliseconds. Omit `trim` for ordinary whole-file playback. Existing untrimmed clips keep the old JSON representation. Use version 0.2.114 or later on editors and nodes that receive trimmed layers.

An explicit excerpt must last at least 40 ms to cover one block at both supported frame rates. During preflight the [native player](../crates/capture/src/player/decoder.rs) resolves the requested interval against the actual file duration. It seeks with preroll and uses source timestamps to select the first picture and slice the audio. The media clock advances in 48 kHz samples. At a loop seam a fractional last block takes its remaining samples from the chosen in point. The end trigger lands on the next applicable video boundary, including any configured media delay.

## Reproduce the local checks

Run `cargo test --workspace --locked` for time parsing, range bounds, layer editing, transition identity, mixer routing and sample-by-sample WAV checks. For the [native decoder and receiver tests](../apps/media-worker/tests/interop/excerpt.rs) use a Windows development machine with the packaged worker, a Chinese system font, FFmpeg and FFprobe.

```powershell
$env:FFMPEG_BIN = (Resolve-Path -LiteralPath target/interop/tools/ffmpeg/ffmpeg-9.0.2-essentials_build/bin).Path
$env:ORANGE_TEST_PROGRAM_WORKER = (Resolve-Path -LiteralPath target/portable-0.2.178/orange-media-worker.exe).Path
cargo test --workspace --locked --test interop -- media::subtitles:: --ignored --test-threads=1 --nocapture
```

The test transfers a five-second video to a fresh library. Its selected interval runs from 1.200 to 4.157 seconds. The source has distinct colours and frequencies inside and outside the selected section. The test measures both RTMP receivers and a recording at 25 and 30 fps, including a pause, loop, end hold, rejected take and restart. Separate fixtures exercise a silent MP4 and three audio formats.

To verify the desktop's automatic cut with independent packet and frame checks, use a new disposable directory for each run.

```powershell
$env:ORANGE_TEST_MEDIA_WORKER = $env:ORANGE_TEST_PROGRAM_WORKER
$env:ORANGE_OUTPUT_TEST_HOME = (New-Item -ItemType Directory -Path "target/interop/trim-$([guid]::NewGuid())").FullName
cargo test --workspace --locked --bin orange-streaming -- media_end_honours_both_trim_points_after_pause_and_background_reopen a_verified_local_video_provides_the_first_frame_on_both_canvases --ignored --test-threads=1 --nocapture
node tools/test-support/automatic-scenes.mjs $env:ORANGE_OUTPUT_TEST_HOME --trim
```

The [automation exercise](../apps/desktop/src/production/tests/automatic.rs) selects 3.295 seconds from a 4.830-second WAV, runs a timed dissolve in the background, reconnects the desk, pauses the excerpt and arms a media-end cut. The [checker](../tools/test-support/automatic-scenes.mjs) independently decodes both streams and the MP4, measures colour and audio boundaries, and compares the video and audio packet hashes where the same encoded data is expected. The original whole-file exercise remains available without `--trim`.

These are local loopback checks. They do not cover real platform latency, macOS device playback or an extended broadcast.
