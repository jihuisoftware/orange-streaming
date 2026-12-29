# Scene overview

In Orange Streaming 0.2.171, open **场景速览…** next to **场景草稿** in the independent studio or the Windows room's scene editor. You can inspect a room's saved layouts while the programme continues. Each tile shows landscape on the left and portrait on the right. The number before the name is the position on this page. The number after the name is the scene ID.

For a layout that just left the programme, [recall a recent scene](scene-recall.md) by visit time and version. The overview remains available for browsing edited layouts or scenes that have never been on air.

## Prepare a scene

1. Search for part of a name or enter an exact ID such as `#12`. The source filters select scenes containing capture, avatar or media layers, including hidden layers. **定位当前预览** clears the search and filter and returns to the page containing the selected draft.
2. Compare the two layouts. A scene can have different placement, visibility and cropping on each canvas. The capture count describes bound layers among the layers that need a capture. A saved binding alone cannot establish that a device is available.
3. Click **选为预览** on a tile. With the overview in front, use Ctrl plus 1 through 6 on Windows, or Command plus 1 through 6 on macOS, to select by page position. Finish editing text or dragging first. Held keys, combined number presses and a simultaneous F9 press do not select a new scene.
4. The window closes and the editor saves the preview selection through the usual draft path. This can start normal device or file preview for the selected scene. Inspect the actual preview, confirm the audio routing and [preload the scene](studio-output.md#预载下一场景) if needed.
5. Use the normal take control to change the programme. F9 is suppressed while the overview is open. The overview does not suspend a running playlist, scheduled take or emergency controls. **关闭速览** closes the browser without selecting another scene.

If a layout cannot load, other tiles can still be used. Repair missing pictures in the editor and select **刷新布局**. A pending edit, save failure or file operation can temporarily prevent selection.

## What the thumbnails show

The overview uses the [static layout rules](../apps/desktop/src/relay/scenes/layout.rs) shared with [transition rehearsal](transition-rehearsal.md). It displays saved text, locally verified pictures and the initial state of timed graphics. Blue blocks represent capture sources, orange represents avatars and green represents video. Audio-only clips are omitted. The overview never requests camera, window, display or microphone access and never decodes a video or starts an avatar. Existing preview and live sources keep their own lifetimes.

The [browser](../apps/desktop/src/relay/scenes/board.rs) keeps one page of up to six layouts and renders them in sequence on one background worker per editor. It releases full-size pictures before rendering the next layout. A changed page invalidates its old textures. A late reply cannot replace newer results. Thumbnails are in memory only. The room and scene formats do not change.

## Check the behavior

```powershell
cargo test --locked --workspace --bin orange-streaming -- relay::scenes::board:: room_scene_overview_preserves_versions production::transition_preview::
```

The [editor tests](../apps/desktop/src/relay/scenes/board/tests.rs) cover placeholder replacement, filtering, page changes, invalidation, a missing asset, pointer input and keyboard handling. The [Windows room test](../apps/desktop/src/relay/scenes/tests.rs) checks undo, redo and the persisted room revision.

Run the live test in a dedicated PowerShell session with a matching portable build and local FFmpeg tools.

```powershell
$env:FFMPEG_BIN = (Resolve-Path target/interop/tools/ffmpeg/ffmpeg-9.0.2-essentials_build/bin).Path
$env:ORANGE_TEST_MEDIA_WORKER = (Resolve-Path target/portable-0.2.181/orange-media-worker.exe).Path
$env:ORANGE_OUTPUT_TEST_HOME = (New-Item -ItemType Directory -Path (Join-Path $env:TEMP ([guid]::NewGuid().ToString()))).FullName
$env:LOCALAPPDATA = $env:ORANGE_OUTPUT_TEST_HOME
cargo test --workspace --locked --bin orange-streaming -- live_scene_overview_changes_only_the_preview_until_an_explicit_take --ignored --nocapture --test-threads=1
```

The [live test](../apps/desktop/src/production/tests/board.rs) opens a red scene, selects a blue preview, then opens the overview again and presses F9. The programme must still be red. After closing the overview a separate F9 command switches both outputs and the recording. FFmpeg decodes every frame and compares the color change with the programme sample clock. See the [development log](progress.md) for actual results and remaining acceptance checks.
