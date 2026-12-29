# Timed subtitles for video layers

Orange Streaming 0.2.113 can display an SRT file with a local MP4. You can prepare a narrated demonstration, a silent product video or a bilingual introduction without a microphone, an avatar or a model. The captions are composited into programme pixels for recording and streaming. Viewers cannot switch them off in their players.

## Try it in the studio

1. Save the [three-cue sample](../assets/templates/OrangeLive.srt) locally. Choose **添加绿幕示例** or add your own MP4 using **+ 视频 / 音乐**. Select its unlocked video layer and click **添加 SRT 字幕**.
2. Open **核对字幕与时间**. The current cue or the next scheduled one appears while **跟随预览** is active. Browse using **上一条**, **下一条** or the cue number. Use **定位到本条字幕** to [seek and pause the preview](media-seek.md) at the selected line. Browsing alone leaves the playhead unchanged. The times include the shift.
3. Pause the video at a known line. Select that line and choose **将本条开始对齐到暂停画面** to set the entire track's shift. A negative value moves captions earlier. A positive value delays them. Manual changes and **归零** apply to both canvases. An offset beyond 60 seconds in either direction requires editing the SRT.
4. Choose **横屏 16:9** and **竖屏 9:16** in turn. Set visibility, size and vertical centre for each canvas. Position is relative to the displayed video rectangle, including aspect fit. For example, if a presenter or card occupies the bottom, move the text near the top on that canvas.
5. Check both layouts before taking the saved draft live. Keep higher layers, presenter captions and cards clear of the text. Sound routing and mute controls do not hide video subtitles. Stop or restart the video to check timing at the end.

Use **更换 SRT 字幕** to update the text while preserving layout and timing. **移除字幕** detaches the file. Replacing the video with different media also detaches its subtitles. Draft changes can be undone. See the [Windows guide](../packaging/windows/studio.md#为视频添加-srt-字幕).

## Format and handoff

Each MP4 layer can carry one UTF-8 SRT file. A byte order mark is optional. Separate entries with an empty line. The number before a timestamp is optional. Use two-digit hours, minutes and seconds, then a comma or period and three digits for milliseconds.

```text
1
00:00:00,320 --> 00:00:01,040
橘子直播
Orange Streaming

2
00:00:01,520 --> 00:00:02,200
欢迎来到宠物街
```

- Files are limited to 1 MiB and 10,000 ordered, non-overlapping cues. Each cue may contain up to three lines of 96 characters each. Text is plain. Markup is displayed literally. Use a supported local font and inspect long lines, which shrink to fit.
- The [asset store](../crates/program/src/scene/assets/clips.rs) checks the bytes and uses a content digest. Moving the original file after import is safe. To apply changes made in another editor, import the new file.
- Only the digest, format and settings enter scene JSON. Scene and room packages include the **entire original file**, even when both layouts hide it. Review the whole file before sharing. Multiple references to the same subtitle file share one copy in a package.
- Existing scenes without subtitles keep their original representation. Use version 0.2.113 or later on all editors, workers and team nodes handling these files. Missing or modified files fail the take without replacing the live scene.

For a speaking character, use [presenter captions](presenter-captions.md) in the rundown. A video's SRT styling and timing remain separate.

## Timing and layering

The [player](../crates/capture/src/player.rs) reports the displayed video's sample at 48 kHz. The [track](../crates/program/src/scene/subtitles.rs) selects a cue at or after its start and strictly before its end. An offset applies to the whole timeline. The first frame within the interval shows the text. A cue shorter than the frame period can fall between samples.

With a [playback range](media-trim.md), keep the original file timestamps. The same offset applies inside the excerpt. Cues outside it never appear. Pause holds the current cue. Restart and loop use clip time again. Even when the final frame stays on screen, reaching the end clears its subtitle. When a transition shares one decoder, both layouts use the same clip time and keep their own subtitle settings. The [renderer](../crates/program/src/scene/render/subtitles.rs) caches only the active text panel for each visible layer on each canvas. The panel stays upright after cropping, mirroring or rotating the picture. It follows layer opacity and the rounded mask. Foreground layers can cover it.

## Reproduce the checks

Run `cargo test --workspace --locked` for parser bounds, storage, timing, compositor and editor interaction tests. On Windows, use the following [local media exercise](../apps/media-worker/tests/interop/subtitles.rs) with the packaged worker, an installed Chinese font and FFmpeg tools.

```powershell
$env:FFMPEG_BIN = (Resolve-Path -LiteralPath target/interop/tools/ffmpeg/ffmpeg-9.0.2-essentials_build/bin).Path
$env:ORANGE_TEST_PROGRAM_WORKER = (Resolve-Path -LiteralPath target/portable-0.2.182/orange-media-worker.exe).Path
cargo test --workspace --locked --test interop -- media::subtitles::captions_follow_the_decoded_video_on_both_outputs_and_recording --ignored --exact --test-threads=1 --nocapture
```

The fixture copies a scene into a fresh library, deletes the source library and plays synthetic coloured footage at 25 and 30 fps. It applies an 80 ms shift, places the text in opposite halves of the two canvases, pauses within a cue, resumes, loops, stops with the last image held, tries a take with a missing subtitle file and restarts. Two independent loopback receivers and one local recording are decoded frame by frame. The **Subtitle evidence** reports compare visible white text intervals to the clip clock, check continuous packet timing and confirm the original connections survived.

These checks detect the timing and location of rendered text. They do not measure text recognition, external platform delay or native Mac playback.
