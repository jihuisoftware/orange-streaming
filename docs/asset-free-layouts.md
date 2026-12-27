# Share layouts without the original assets

Orange Streaming 0.2.124 adds `.orange-layout` for reusing the design of one or more scenes. A recipient supplies the actual words and local files. The format can be created from the saved deck even if the sender's original media is offline.

## Try the three-scene set

Open **纯布局… → 试用三场布局** in either scene editor, or [download StudioSet](../assets/templates/StudioSet.orange-layout). Select the pages you want, enter local scene names and choose **看排版** to inspect each orientation. The diagram shows the initial rectangles, not a live camera or a decoded poster.

The example contains six numbered slots.

| Slot | What to supply | Where it appears |
| --- | --- | --- |
| 1 | A show title | All three scenes |
| 2 | A PNG or JPEG logo | All three scenes |
| 3 | A local MP4 | Main demonstration |
| 4 | An optional SRT for the video | Main demonstration |
| 5 | A local presenter selected in the editor | Main demonstration |
| 6 | A closing line | End card |

The following frames came from two local test receivers. The pink paw, video, subtitles, text and duck were supplied on the receiving computer. None is embedded in the layout file. The opening timer is a display only. To switch at zero, explicitly [schedule the next scene](scene-timers.md#choose-what-happens-at-zero).

| Scene | Landscape | Portrait |
| --- | --- | --- |
| Opening | ![Landscape opening](evidence/windows-0.2.124-layout-wide-0.png) | ![Portrait opening](evidence/windows-0.2.124-layout-tall-0.png) |
| Demonstration | ![Landscape demonstration](evidence/windows-0.2.124-layout-wide-1.png) | ![Portrait demonstration](evidence/windows-0.2.124-layout-tall-1.png) |
| Closing | ![Landscape end card](evidence/windows-0.2.124-layout-wide-2.png) | ![Portrait end card](evidence/windows-0.2.124-layout-tall-2.png) |

## Export and reuse

1. Save the changes to the room. Under **纯布局…** choose **导出当前纯布局** for the selected scene or **导出全部纯布局** for the room's scene sequence. Save to a new filename. The ordinary **导出当前场景** and **导出场景模板** buttons still produce full packages containing the original media.
2. On another machine, open **导入纯布局…**. On the same machine you can use **套用当前布局…** directly. Tick the scenes to append. The room has space for 32 scenes in total.
3. Enter the text, select an image, video, audio file or subtitle track, or choose **沿用房间素材** to reuse a matching file in the current room. A single selection fills every reference with that number. A presenter slot takes the explicitly selected local character. The recipient can choose a different version.
4. **跳过此项** omits the corresponding layers. Omitting a video also omits its captions. Omitting a subtitle leaves the video. Omitting a timer's completion message switches the ending to zero. A previously populated scene cannot be reduced to zero layers.
5. Choose **确认追加所选场景**. The first new scene becomes the draft selection. Saving the group gives one undo step. No live take, publication, playback of replacement audio or capture binding is requested. Cancelling before confirmation copies no selected files. A failed import leaves the scene list unchanged. Files successfully imported before a later failure can remain in the local library.
6. Check both layouts, the [source masks](source-masks.md), fonts and playback. Rebind each capture locally. Unlock layers if needed. Review audio destinations before unmuting any replacement clip. Make a local recording before switching the scene live.

The [Windows guide](../packaging/windows/studio.md#只分享布局不带素材) uses the control names shown in the application.

## What travels

| Preserved | Excluded or reset |
| --- | --- |
| Page order, layer order, lock and visibility, background, layout bounds, crop, colour effects, opacity, masks and motion | Room and scene names, original IDs, original wording, timer messages and font files |
| [Scrolling text](scrolling-text.md) direction, speed, gap, entry, repeat and background | Announcement text and current scroll position |
| [Slideshow](slideshows.md) order, per-page duration, end mode, paused start and stretch | Image contents, file names and active page. Omitting an image removes its pages |
| [Clean recording](clean-recording.md) exclusion on each visual layer | Per-show recording choice and directory |
| Timer mode, duration, size, warning colours and end style | Runtime positions, live edits, scheduled actions and stop approval |
| Media type, repeat, stretch, hide-at-end, fades, audio sends and caption placement | Asset bytes, filenames, content digests, trim range, audio gain, caption shift and unmute state |
| Presenter slot, capture kind, delay and loss protection | Actor identity, model, voice, device selection, paths, account information and streaming destinations |

Replacements start at the beginning with their audio muted. Test-pattern tones are off. Image, media, subtitle and presenter references are grouped by original identity within one export. Wording is assigned fresh slots on export, even if two titles happen to match. A layout reveals design choices such as timing, the number of media layers and which files were reused. Review these before sharing. A [room package](scene-studio.md#房间移交) remains the appropriate format when the complete room, playlist or original assets should travel.

## Verification

The [format implementation](../crates/program/src/scene/blueprint.rs) uses a bounded, versioned JSON document with typed fields. The loader checks the reference types, scene limits, layers and settings before opening the replacement form. File paths only come from local choices. The default tests check private markers in hidden and visible layers, invalid documents, missing references, omitted video captions, cancellation, failed file import, repeated assignments and undo.

```powershell
cargo test --workspace --locked
$env:FFMPEG_BIN = (Resolve-Path target/interop/tools/ffmpeg/ffmpeg-9.0.2-essentials_build/bin).Path
$env:ORANGE_TEST_PROGRAM_WORKER = (Resolve-Path target/portable-0.2.142/orange-media-worker.exe).Path
$env:ORANGE_TEST_LAYOUT_FRAMES = (New-Item -ItemType Directory -Path (Join-Path $env:TEMP ([guid]::NewGuid()))).FullName
cargo test --workspace --locked --test interop -- layouts:: --ignored --test-threads=1 --nocapture
```

The [native fixture](../apps/media-worker/tests/interop/layouts.rs) fills the example with source-side markers, exports the resulting three scenes, drops the source directory and fills the exported layout again. The second file has eight slots because the three titles are now independent. It checks logo reuse, the replacement video and subtitle interval, local presenter activation and silent output despite an audible test signal in the replacement. It also verifies that the two local connections survived both takes. This is a Windows test with separate temporary directories. A native Windows to macOS exchange is still pending.
