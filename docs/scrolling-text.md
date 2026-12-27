# Scrolling text

Use **+ 滚动文字** for a notice, a guest introduction or a schedule. A narrow studio groups the button under **+ 添加图层**. The same control is available in the Windows room editor. See the [operator steps](../packaging/windows/studio.md#添加滚动文字).

## Compose and rehearse

- Type in the text box, choose a colour and font size, then place the strip separately on the two canvases. New strips sit near the bottom. Enabling **开启滚动文字** on an existing title keeps its original bounds. A tall title may need a shorter rectangle for a narrow background bar.
- **向左滚动** starts the line at the left and moves it left. **向右滚动** aligns it to the right and moves it right, preserving glyph order. Select **从边缘进入** to bring the first copy on from outside the opposite edge. The backing appears immediately. For an introduction over a dissolve, allow enough time for the text to enter.
- Clear **文字条底色** for transparent space around letters. A background colour fills the entire strip. Layer opacity, [effects and keyframes](layer-motion.md) apply to the result.
- For a continuous notice, turn on **循环滚动** and adjust the gap. A short notice may appear several times in one viewport. For a one-time announcement, turn the loop off. The text, border and background disappear together once the line clears. The programme continues.
- Use **重播滚动** to rehearse scene motion, timers and scrolling from zero. **首轮定位** covers the longer first pass across both canvases, including the entry and any repeat gap. It also covers longer timers and motion tracks. Rehearsal leaves the live programme and media playheads alone. Disabling scrolling keeps the title and clears its scroll settings. Use undo to recover them.

## Timing and rendering

The first incoming frame of a take starts the scene clock. Preloading consumes no scroll time. An outgoing scene keeps scrolling through the transition. A duplicate take request leaves the current pass alone. Taking the scene again after another scene starts a fresh pass. Use [live text controls](live-text.md) to change or replay the current announcement. For a permanent edit, change the draft and take the updated scene.

The compositor calculates travel in whole pixels from the elapsed 48 kHz sample count, speed and output short edge. At 720p, 120 px/s moves 60 pixels in half a second. At 1080p it moves 90. The editor samples a 720p canvas for its smaller preview. A [video subtitle](media-subtitles.md) follows media time independently.

A strip is a single line. Newlines become spaces during scrolling and remain in the original title. Font size is limited by the layer height. Long lines move through the viewport at that size. Glyphs use the local Chinese-capable system font. Different font metrics may affect the length of a pass on another computer. Check both layouts after moving a scene.

Before the first frame the compositor builds a bounded alpha strip and a reusable RGBA viewport per canvas. It samples only the current window into that strip. When only text advances on a static scene, the compositor repaints the affected rows and columns, including other overlapping layers. The strip has a 12 MiB alpha budget. Unsupported glyphs and oversized strips fail preparation with an editor error.

## Saved scenes

Version 0.2.132 adds an optional `ticker` object to text **layers**. Existing static titles omit the field. The input still holds the text, RGB and size, with the same 120 character, four line and 12–160 size limits. The example shows the settings created by the editor.

```json
{
  "direction": "left",
  "speed": 100,
  "gap": 120,
  "repeat": true,
  "from_edge": false,
  "background": [23, 38, 57]
}
```

The direction accepts `left` or `right`. Speed is 20–480 reference pixels per second. Gap is 0–1440 reference pixels. Set the background to `null` for transparency. Both canvases share these settings and use their own layout bounds, crop, visibility, effects and motion.

Scene packages retain the copy. A [layout export](asset-free-layouts.md) preserves scroll settings and asks the recipient for new wording. Use matching editor and worker builds for scenes containing this field. Older builds with strict readers may reject them. Turn off scrolling before exporting to those builds.

## Local regression

Run from the workspace root. The second command group uses a packaged Windows worker and FFmpeg with two loopback RTMP receivers and a portrait recording.

```powershell
cargo test --locked --workspace -- ticker
cargo xtask package-portable
$env:ORANGE_TEST_PROGRAM_WORKER = (Resolve-Path target/portable-0.2.137/orange-media-worker.exe).Path
$env:FFMPEG_BIN = (Resolve-Path target/interop/tools/ffmpeg/ffmpeg-9.0.2-essentials_build/bin).Path
cargo test --locked --workspace --test interop -- transitions::ticker:: --ignored --test-threads=1 --nocapture
```

The decoder measures opposite edges of a moving glyph against packet timestamps at 25 and 30 fps. The five frame counts cover blank intervals, incoming dissolve, first pass, return after another scene and repeated text. Displacement spread is the range of the observed glyph offset relative to expected travel in each measured pass. It includes thresholding, pixel rounding and packet timestamp precision. The check also covers file round-trip, mismatched preload rejection, duplicate takes, connection continuity and clearance of the one-time background. Real accounts, native macOS rendering and sustained live operation remain separate acceptance tasks.
