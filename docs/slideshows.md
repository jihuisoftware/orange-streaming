# Image slideshows

Version 0.2.135 adds a timed set of still images as one layer in a scene. It works for a product gallery, a set of lesson slides or a holding screen. A presenter can step through pages while other layers, speech, music and recording continue. No camera, avatar, model or third-party broadcaster is required. See the [Windows operator guide](../packaging/windows/studio.md#添加图片轮播).

## Prepare a set

1. Choose **+ 图片轮播** in the independent studio or a Windows room. On a narrow studio window, open **+ 添加图层** first. Select PNG or JPEG files. The initial order follows the file picker. Check it in the editor.
2. Select **图 1**, **图 2** or another number to inspect that page on the composited draft. Use **图片前移**, **图片后移**, **移除本张**, **追加图片…** and **替换本张…** to edit the list. At least one page must remain. Deleting the layer removes the set from the scene. A batch is one undoable change. If the original list changes while the picker is open, select the files again.
3. Set the selected page's duration in milliseconds or use a quick duration button. New pages start at three seconds. Appended pages inherit the last page's duration. A replacement keeps that page's duration. **全部同长** copies the selected duration to the rest of the set.
4. Choose what happens after the final page. **循环翻页** starts over. **停在末张** holds the last picture. **播完隐藏** clears the whole layer including its border. Other scene sources continue in all three cases.
5. For a manual presentation, enable **上场时暂停**. For an unattended playlist or supervised job, leave this off so the set advances without a local controller.
6. **预演图片轮播** plays the draft timeline from zero, including timed text, timers and keyframes. Even a set configured to open paused can be rehearsed automatically. **首轮定位** scrubs the first pass. Changing the rehearsal position leaves the live programme and file decoders alone.

Both canvases have the same page order and timing. Edit their positions, sizes, crop, visibility, colour effects, borders and [keyframes](layer-motion.md) separately. By default each picture keeps its aspect ratio within the current bounds. **拉伸填满** stretches all pages. Check wide and tall originals in both layouts.

## Present live

During recording or publishing, find **播出图片轮播** and identify the layer by number. The row displays the page number, count, time remaining and paused or finished state. The controls affect only that layer for this visit.

| Control | Behaviour |
| --- | --- |
| **暂停轮播图片** | Freeze the exact page position at the accepted programme sample. |
| **继续轮播图片** | Resume with the remaining duration preserved. |
| **上一张** and **下一张** | Jump to the beginning of the neighbouring numbered page, wrapping at either end. |
| **跳转图片** | Choose a numbered page directly. Manual jumps preserve a pause. |
| **重播图片** | Start automatic playback from page one, including after the layer has hidden. |

The worker confirms the operation on a programme frame. Taking another scene, changing standby or using an outdated revision can invalidate a pending request. Check the monitor before retrying. A background handoff keeps the current visit. A new visit uses the saved start mode and first page, even when returning to a scene used earlier. An incoming dissolve counts from the first incoming frame. Time spent preparing a preload does not advance the set.

The controls are available on locally operated scene programmes. Live page commands are separate from [live text edits](live-text.md), per-file playback, automatic scene changes and presenter speech. The playback state and event export identify a layer, operation and page without listing source paths or image digests.

[Slideshow end conditions](slideshow-automation.md) let the independent studio follow the last picture into another scene. Linked controls require confirmation because a page change can affect a pending take or an approved shutdown.

## Files, limits and privacy

- A scene has a combined limit of 24 slideshow pages. Each page lasts 500–600,000 ms. Reusing a picture still counts as another page.
- The existing still-image limits apply. Each original can be up to 16 MiB, 8,192 pixels on either edge and 16,777,216 decoded pixels. All distinct pictures loaded for a scene share a 25,165,824-pixel budget. For example, eleven 1920 × 1080 images fit if no other pictures consume that budget. Downsize large originals before adding a long sequence.
- The programme prepares each visible layer's entire set before switching. A failed load or changed original blocks the new scene. A previously prepared set continues from its decoded copies. The compositor recomputes the aspect fit and [source masks](source-masks.md) for the current page.
- A mask authored on the slideshow covers the same source-relative area on every page. A mask inherited from a different layer applies only to matching originals. A separate layer that uses one of the slideshow images also inherits the slideshow's own exclusions. Recheck all pages when replacing or reordering them.
- A full scene or room package includes the original files, even from hidden layers or masked regions. Each distinct original is written once. A [layout-only export](asset-free-layouts.md) preserves timing and reusable image slots. Recipients can provide their own files or skip a slot to omit every occurrence of that image. If no pages remain, the layer is omitted. A nonempty template must retain at least one layer.
- The portable input kind is `slideshow`. Its `show` contains an ordered `slides` list of `digest` and `duration_ms` pairs plus `stretch`, `end` and `start_paused`. The end modes are `loop`, `hold` and `hide`. Earlier scenes keep their existing input types. Use compatible editor and worker versions before introducing the new input.

## Local regression

Use the packaged Windows media worker and FFmpeg. The desktop test needs a fresh temporary profile. None of the fixtures contact an external streaming account.

```powershell
cargo test --locked --workspace -- slideshow
cargo xtask package-portable
$env:FFMPEG_BIN = (Resolve-Path target/interop/tools/ffmpeg/ffmpeg-9.0.2-essentials_build/bin).Path
$env:ORANGE_TEST_PROGRAM_WORKER = (Resolve-Path target/portable-0.2.162/orange-media-worker.exe).Path
$env:ORANGE_TEST_MEDIA_WORKER = $env:ORANGE_TEST_PROGRAM_WORKER
$env:ORANGE_OUTPUT_TEST_HOME = (New-Item -ItemType Directory -Path (Join-Path $env:TEMP ([guid]::NewGuid()))).FullName
cargo test --locked --workspace --test interop -- slideshow:: --ignored --test-threads=1 --nocapture
cargo test --locked --workspace --bin orange-streaming -- slideshow_panel_can_step_a_paused_show_and_reattach --ignored --test-threads=1 --nocapture
```

The [native test](../apps/media-worker/tests/interop/slideshow.rs) decodes two local RTMP streams and an MP4. It checks every frame against authored colours, a page-specific inherited exclusion and accepted samples. It also checks the audio packet cadence and decoded test tone during manual and automatic changes. The [studio fixture](../apps/desktop/src/production/tests/slideshow.rs) exercises the buttons, background handoff and exported events. The [core tests](../crates/program/src/scene/slideshow/tests.rs) check timing, transparency, fitting, masking, portable packages and layout bindings.

The native file picker itself, public channels, sustained operation and native macOS presentation remain separate acceptance checks.
