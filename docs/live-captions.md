# Change presenter captions on air

Orange Streaming 0.2.173 lets an operator edit presenter speech and product headings during a local broadcast. The independent studio and Windows room share the controls. Each layout has its own line count, type size, alignment, margins, colors and visibility. One apply action updates both layouts on the same programme frame.

## Operator workflow

1. Before starting the programme, enable **画面显示播报字幕和商品段标题** in the presenter's rundown. Check both layouts in [caption rehearsal](presenter-captions.md). The live control is available only to a local show launched with captions and a speaking presenter. An older worker, visual-only presenter, external feed, team node or recording without a presenter does not offer it.
2. Open **直播字幕** in the studio output controls or Windows room console. Select **横屏字幕** or **竖屏字幕**. Set **显示播报文字** and **显示商品标题** separately. A heading requires a product cue. When a cue has no product title, enabling the heading cannot invent one.
3. Try **大字双行** or **留出右下角**, or choose the exact settings. The presets preserve the heading visibility choice. **复制到另一画幅** copies the complete settings including both visibility switches. Check the summary for each canvas.
4. The two silent examples use a 720p layout and fixed local text. Move the sample cursor to check page wrapping. **上方卡片** and **下方卡片** simulate placement around a graphic. These actions cannot publish the example, change an on-air card or interrupt playback.
5. Choose **应用本场字幕**. Wait for the version number and programme timestamp. This marks the first render cycle using the new settings. A visible change needs an active presenter cue. Check the actual programme and receivers separately. Encoder and player delays are outside this timestamp.
6. To clear text, choose **隐藏两屏字幕和标题**, check the preview and apply. The voice continues. **恢复开播排版** stages the settings from launch. **放弃调整** returns to the last applied pair. Closing the panel keeps uncommitted choices in this editor until the session or active revision changes.

The settings apply for this session, including after scene changes and returning from [human takeover](studio-output.md#主持与真人接管复验). A standby screen or a suspended host still suppresses the captions. A normal recording includes the same captions as the programme for its canvas. A [clean recording](clean-recording.md) continues to exclude presenter speech and product graphics from the picture. Verify the audio mix separately. Attached video subtitles and authored text layers have their own controls.

## State and compatibility

The [worker controller](../apps/media-worker/src/caption_control.rs) keeps the launch settings, applied pair and one pending revision in memory. A reconnecting controller reads the worker's active settings. Repeated revisions, an invalid view, the wrong session and an unchanged layout are refused. Both views are validated before a revision is reserved. The [renderer](../crates/program/src/captions.rs) rebuilds cached text when necessary and repaginates the same phrase at its current audio cursor. It does not restart the clip. Page timing remains approximate within the phrase.

The [control message](../crates/program/src/captions/live.rs) carries the revision and visual settings. Launch files, room drafts and saved scripts remain unchanged. The history event records the revision and programme time. It omits phrases, product names, rehearsal examples and settings.

## Reproduce on Windows

Use a dedicated PowerShell session, the matching portable package, a local Mandarin voice and FFmpeg. The tests create an isolated profile, two loopback receivers and local recordings. They do not require a public platform or microphone.

```powershell
cargo test --locked --workspace --bins --lib -- caption_control:: captions::
$env:FFMPEG_BIN = (Resolve-Path target/interop/tools/ffmpeg/ffmpeg-9.0.2-essentials_build/bin).Path
$env:ORANGE_TEST_PROGRAM_WORKER = (Resolve-Path target/portable-0.2.182/orange-media-worker.exe).Path
$env:ORANGE_TEST_MEDIA_WORKER = $env:ORANGE_TEST_PROGRAM_WORKER
$env:ORANGE_OUTPUT_TEST_HOME = (New-Item -ItemType Directory -Path (Join-Path $env:TEMP ([guid]::NewGuid().ToString()))).FullName
$env:LOCALAPPDATA = $env:ORANGE_OUTPUT_TEST_HOME
cargo test --locked --workspace --bin orange-streaming -- windows_presenter_layout_is_opt_in studio_live_captions_do_not_change --ignored --test-threads=1 --nocapture
cargo test --locked --workspace --test interop -- presenter_live_layout_applies caption_layout_avoids_cards --ignored --test-threads=1 --nocapture
```

The [studio pointer test](../apps/desktop/src/production/tests/host/captions.rs) checks staging, application, takeover, restoration and unchanged notebook bytes. The [Windows room test](../apps/desktop/src/relay/caption_tests.rs) runs a full-screen presenter in two sessions with opposite launch choices. The [receiver exercise](../apps/media-worker/tests/interop/captions/live.rs) checks five display states, heading visibility, speech panel edges, audio continuity and clean recording at 25 or 30 fps. See the [development log](progress.md) for results and limits.
