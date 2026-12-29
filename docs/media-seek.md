# Seeking in a draft preview

Orange Streaming 0.2.115 adds a timeline to each local MP4, WAV, M4A and MP3 preview. Use it to find a demonstration, pick an edit boundary or inspect a subtitle without waiting for the whole file to play.

## Position one layer

1. Find **预览素材** in the scene preview. Each row identifies its layer and media type. Drag the timeline and release at the desired time. The selected preview pauses as the decoder loads the target. Other layers keep their own playheads.
2. Choose **精确定位…** to enter an original timecode such as `00:01:05.500`. Press Enter or click **定位并暂停**. The controls also move by one second or 40 ms in either direction. The smaller step matches the 25 fps preview cadence. A different source frame rate can repeat or skip source pictures.
3. Choose **到入点** or **到末尾** for the first or last selectable millisecond of the [playback range](media-trim.md). A typed position outside the range is rejected. The out point itself belongs to the following interval.
4. Choose **继续** to play from the paused position. **从头播放** restarts at the saved in point. To keep a new boundary, open **编辑播放区间…**, use the paused position as an in or out point, review the duration and apply the range.

When the timeline spans an excerpt, the position beside it and the precise time field refer to the original file. The ordinary elapsed counter still measures time inside the excerpt. Wait for the loading indicator to clear before marking a boundary. The original file and scene are unchanged by navigation alone.

See the [Windows operator guide](../packaging/windows/studio.md#定位草稿中的素材) for the Chinese workflow.

To check the proposed in and out points together, [loop the unsaved excerpt](media-trim.md#loop-before-applying). Stop the trial to resume normal timeline navigation.

## Check a subtitle

Select a video layer with [SRT subtitles](media-subtitles.md). Open **核对字幕与时间**, browse to a cue and click **定位到本条字幕**. The editor applies the signed subtitle offset before checking the cue against the playback range.

| Situation | Jump target |
| --- | --- |
| Cue starts inside the range | Shifted cue start |
| Cue starts earlier and continues across the in point | In point |
| Cue ends at or before the in point | Disabled |
| Cue starts at or after the out point | Disabled |

Browsing the text alone leaves playback unchanged. Jumping to a cue only moves the preview. **将本条开始对齐到暂停画面** changes the timing of the entire track, so use it only when adjusting sync.

## What happens during a show

The desktop sends these commands directly to [the draft player](../crates/capture/src/player.rs). Draft navigation sends no live transport command. To reposition the on-air file, prepare and confirm a [live media cue](live-media-cues.md) in the programme controls. A normal cut uses the saved in point. Existing rules for sharing a progressing file across a transition still apply. The preview position does not become a new starting point for the worker or change an armed media-end trigger.

The [request state](../crates/capture/src/player/requests.rs) keeps the latest target on the existing decoder thread. Each request carries a new generation. A late image, audio block or failure from an older request cannot replace the new selection. The player clears buffered samples and media delay, and the studio invalidates queued audition audio and the affected cached texture. The decoder seeks with preroll, then selects the picture covering the requested source time. A resumed loop returns to its original in point after the first partial pass.

## Reproduce the regression

Run `cargo test --workspace --locked` for the timecode, slider, range, stale block, audition and sample-boundary tests. The WAV exercise issues 160 successive positions followed by the final request. It checks paused silence, original time, resumed audio and fractional loop seams at both programme rates.

On Windows, use an isolated studio profile, an installed Chinese font, FFmpeg and the [desktop isolation test](../apps/desktop/src/production/tests/seeking.rs).

```powershell
$env:FFMPEG_BIN = (Resolve-Path -LiteralPath target/interop/tools/ffmpeg/ffmpeg-9.0.2-essentials_build/bin).Path
$env:ORANGE_TEST_MEDIA_WORKER = (Resolve-Path -LiteralPath target/portable-0.2.181/orange-media-worker.exe).Path
$env:ORANGE_OUTPUT_TEST_HOME = (New-Item -ItemType Directory -Path "target/interop/seek-$([guid]::NewGuid())").FullName
cargo test --workspace --locked --bin orange-streaming -- production::tests::seeking::draft_seek_and_subtitle_jumps_cannot_move_the_live_playhead --ignored --exact --test-threads=1 --nocapture
```

The fixture generates a 32-second MP4, selects seconds 1 through 29 and starts a recording and two loopback receivers. It uses the editor controls to inspect green and blue footage outside the opening red section. The first two subtitle jumps land at 19.300 and 26.300 seconds after a 100 ms shift. A 40 ms step crosses a cue edge in each direction. The last position remains paused at 28.999 seconds.

Read the **Preview seek evidence** lines for each rate. The test checks the actual preview pixels and the saved scene, then decodes both RTMP captures and the MP4. Every downscaled output frame must stay red and the later section's tone must remain below the test threshold. The checks establish isolation on one Windows computer. Real service playback, long broadcasts and native Mac navigation need separate trials.
