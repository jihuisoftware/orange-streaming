# Live text controls

Orange Streaming 0.2.133 lets an operator correct an existing title, hide a lower third or replay a [scrolling announcement](scrolling-text.md) during a live programme. The saved scene stays unchanged. See the [Windows operator instructions](../packaging/windows/studio.md#播出中更改文字).

## Make a correction

1. In the independent studio or a local Windows room, take a scene containing a text layer. Recording alone is sufficient. You can start with **+ 滚动文字**. The **播出文字** panel shows the current scene's unlocked text layers with their layer numbers, canvas assignments and scrolling modes.
2. Check the layer number against the programme monitor. The list omits locked layers and layers with no visible, nonzero-opacity layout. An assigned layer may still be covered, cropped or faded out by other scene content.
3. Choose **替换文字…** and enter the complete replacement. **核对新文字** opens a review of the wording. Use **返回修改** to revise it or **取消文字操作** to discard it. Only **确认替换上屏** sends the new text. The operator types a fresh line because worker snapshots omit the original and replacement wording.
4. Check the on-screen receipt and the programme monitor. Both outputs use the layer's existing style and their own placement. A scrolling layer starts from its first frame. A single pass can finish earlier on the narrower canvas. The controls distinguish a finished pass from a manually hidden layer.

A title accepts 1–120 characters and up to four lines. Line breaks appear as spaces in a scrolling layer. Both canvases must be able to render the new wording. If font or size checks fail, the existing output continues.

| Control | Result after the worker applies the change |
| --- | --- |
| **隐藏文字** | Immediately requests hiding the entire layer, including its background and border. |
| **重新显示…** | Shows the current wording again and restarts scrolling. |
| **重播文字…** | Restarts the current scrolling announcement, including one that has finished. |
| **恢复原文…** | Shows the text from the start of this visit and discards the temporary replacement. |

Showing, replaying and restoring each require confirmation. Replacing text on a hidden layer shows the new text. The controls do not move the layer, restart [keyframes](layer-motion.md), rewind media, reset [timers](live-timers.md) or change [live cards](live-cards.md). To change layout or preserve new wording for the next show, edit the draft separately.

## Lifetime and safety

Use [live layer controls](live-layers.md) to fade a title without editing its text or restarting a ticker. A hidden title stays hidden until the corresponding text control restores it.

- A background handoff keeps the applied state. A pending local review expires if the session, scene visit, standby generation or text revision changes. A new take starts with the authored text. Retrying the last accepted take leaves the live edits intact.
- The authenticated local controller submits a scene version, layer, text revision and standby generation with the requested operation. The worker builds both images away from the frame lock and checks the target again before accepting the request. It reports a revision on admission and the actual sample and outcome when processing the frame.
- A take already in progress or an active standby blocks editing. A scheduled scene change or capture loss on the target frame can cancel a queued request. Review the status and the monitor before retrying. A stale request cannot affect a later visit.
- Standby protects the programme output. A previously applied correction remains part of the current visit after standby. Check it before returning to air.
- History and diagnostic export include the action, frame time, layer and revision. **The confirmed words are visible to viewers and can be present in video recordings, monitors and replays.** A full scene package continues to include the authored wording.
- These controls apply to locally operated scene programmes. External RTMP relay, preview only, full-screen character mode and supervised node jobs are outside this control path. The editor and worker must support the feature.

## Local regression

Use a fresh test home for the desktop test. The [worker checks](../apps/media-worker/tests/interop/live_text.rs) generate temporary scenes, two loopback RTMP receivers and a local MP4. The [studio check](../apps/desktop/src/production/tests/live_text.rs) drives the actual edit buttons and reconnects to the background session.

```powershell
cargo test --locked --workspace -- live_text
cargo xtask package-portable
$env:FFMPEG_BIN = (Resolve-Path target/interop/tools/ffmpeg/ffmpeg-9.0.2-essentials_build/bin).Path
$env:ORANGE_TEST_PROGRAM_WORKER = (Resolve-Path target/portable-0.2.140/orange-media-worker.exe).Path
$env:ORANGE_TEST_MEDIA_WORKER = $env:ORANGE_TEST_PROGRAM_WORKER
$env:ORANGE_OUTPUT_TEST_HOME = (New-Item -ItemType Directory -Path (Join-Path $env:TEMP ([guid]::NewGuid()))).FullName
cargo test --locked --workspace --test interop -- live_text:: --ignored --test-threads=1 --nocapture
cargo test --locked --workspace --bin orange-streaming -- live_text_panel_reviews_new_copy_and_reopens_the_same_visit --ignored --test-threads=1 --nocapture
```

For each of 25 and 30 fps the decoder compares title width, ticker visibility and packet times with seven edit receipts. It checks a preloaded take, a duplicate take, re-entry, continuous receiver connections and exported events. A separate classic room recording compares the media position and programme sample before and after a correction while a countdown continues. Real channels, long runs, physical capture and native macOS acceptance remain open.
