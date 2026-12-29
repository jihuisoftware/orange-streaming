# Presenter captions

Orange Streaming 0.2.134 lets the presenter use a larger two-line caption on a phone layout while keeping a single line and a product title on the landscape programme. The editor renders both layouts at the same speech position. See the [Windows operator instructions](../packaging/windows/studio.md#设置播报字幕与商品标题).

## Set up a show

[Presenter gestures](presenter-gestures.md) leave the caption source and speech timing unchanged.

1. Open **虚拟主持** in the independent studio or **节目编排** in a Windows room. Under **播报顺序**, enable **画面显示播报字幕和商品段标题** and expand **字幕排版与预览**.
2. Select **横屏字幕** or **竖屏字幕** to edit one canvas. **大字双行** sets two large yellow lines on a dark background. **留出右下角** uses a left-aligned layout with extra space at the right and bottom. Both presets replace the selected canvas settings.
3. Choose the line count, text size, margins, alignment and colours. Clear **显示商品标题** on a canvas that should carry speech alone. A product heading uses the left margin and its own top margin and font size. Copying settings replaces the other canvas's style. Reset affects only the selected canvas.
4. Switch between **示例台词** and **当前段落**. The sample includes a product heading. The selected rundown segment shows its actual title only for a product segment. Drag **播报进度** to check page breaks. A phrase can span more pages in portrait than landscape.
5. Try **上方卡片** and **下方卡片**. The rehearsal uses a sample [information card](live-cards.md) and a plain background. The vertical guides are local to the preview. They represent the two side margins. The controls do not synthesize audio or publish a graphic.
6. Check the programme at the intended resolution before going live. The renderer moves speech and product captions to avoid live cards. It cannot infer where a presenter's face, an authored text layer, required model attribution or a platform's own controls will appear.

## Style and timing

| Setting | Range or choice | Default |
| --- | --- | --- |
| Speech size at 720p | 24–56 | 40 |
| Lines per speech page | 1 or 2 | 1 |
| Text alignment | Left, centre, right | Centre |
| Left and right margins | 5–30% of canvas width independently | 10% each |
| Bottom margin | 13–36% of canvas height | 13% |
| Product title | Visible or hidden | Visible |
| Product title size at 720p | 22–42 | 36 |
| Title top margin | 5–16% of canvas height | 10% |
| Colours | Translucent dark backdrop with white text, dark with yellow, light with dark | Translucent dark |

The two canvases share the audio cursor. The worker estimates the current character from the rendered position in each speech clip. Each output wraps and pages the corresponding text using its local font and its own width. A final single line in a two-line passage stays on the lower baseline. The preview uses 720p and a percentage cursor. Font metrics, padding and output resolution can change page boundaries. Timing is approximate within a clip.

A visible card reserves the vertical area of its full animation. A product title can move up to clear an upper card. When the speech panel would touch a lower card, the renderer moves it above the card for that interval. The configured margins remain in the draft. The presenter captions disappear on human takeover and resume with speech after handback. [Video subtitles](media-subtitles.md) use the media clock. [Live text](live-text.md) controls authored text layers independently.

With [clean recording](clean-recording.md) selected, the network programme still receives presenter captions and product titles. The recording omits both graphics. Check the recording mix separately for the voice.

## Room and worker compatibility

The layout travels with the rundown. In the independent studio, it is saved with the presenter notebook. In classic Windows rooms it is saved in the room database. Editing the saved plan does not change a running show. From 0.2.173 an operator can [adjust the current session](live-captions.md) when captions were enabled at launch. Rehearsal choices, the sample text and the simulated card are local. A standalone scene package excludes the presenter notebook.

The optional `caption_layout` field contains `landscape` and `portrait` styles. Old rundowns without this field retain the default positioning and colours. Updating a custom layout requires a matching worker. To share with an older strict reader, reset both canvases to their defaults before exporting the rundown. Closing the settings or disabling captions preserves custom styles.

## Local regression

Use the matching Windows portable workers, a local Mandarin voice and FFmpeg. The native test uses synthetic script content, built-in characters, local RTMP receivers and a temporary MP4. It does not require a microphone, a model or a streaming account.

```powershell
cargo test --locked --workspace -- captions::
cargo xtask package-portable
$env:FFMPEG_BIN = (Resolve-Path target/interop/tools/ffmpeg/ffmpeg-9.0.2-essentials_build/bin).Path
$env:ORANGE_TEST_PROGRAM_WORKER = (Resolve-Path target/portable-0.2.182/orange-media-worker.exe).Path
cargo test --locked --workspace --test interop -- captions::caption_layout --ignored --test-threads=1 --nocapture
```

The [decoder test](../apps/media-worker/tests/interop/captions.rs) checks each layout before the first card, during the lower card, during the upper card, under human control and after the presenter returns. It checks the card stripe independently, measures caption edges and title visibility, inspects audio packet cadence and measures speech peaks around takeover. Pixel measurements use half-resolution luma frames. The [renderer tests](../crates/program/src/captions/tests.rs) also check large text and the card animation area at 540p, 720p and 1080p.

Platform overlays, actual streaming accounts, physical capture, long runs and native Mac rendering remain separate acceptance tasks.
