# Preload and schedule a scene in a Windows room

From 0.2.162, open **直播中控 → 场景制作**. A local scene recording is enough to try the switcher. It works with no presenter, model, external encoder or public destination. The full-screen actor and standalone test sources keep their original controls. An external RTMP relay leaves scene changes to the upstream encoder.

Find a saved layout in the [scene overview](scene-overview.md). Selecting a layout opens it for preview before any manual take.

For a manual change of picture and sound, [link a preloaded scene to a mix memory](scene-mix-take.md). Recheck all three sends before confirming.

## Rehearse the transition

1. Save two scenes. Choose **转场预演…** and select the outgoing and incoming layouts. Inspect the landscape and portrait compositions, play through the effect or move one frame at a time. The preview uses static layouts and placeholders for live inputs and avatars. First frames of local video are optional.
2. Choose **应用到手动切场** to change the transition settings. You can also apply the effect to a selected [playlist](room-playlists.md) draft entry. Applying an effect does not take the scene. The rehearsal window suspends F9.
3. Close the preview. Check the actual live sources, audio levels and privacy masks in the normal scene editor. See [Transition rehearsal](transition-rehearsal.md) for rendering details.

## Make a manual take

To prepare a return shot, use [recent scenes](scene-recall.md). The local worker keeps up to six distinct departures even when the operator closes and reopens the desk. The editor checks the saved layout and active device bindings before selecting it for preview.

Start a recording or stream. Select the next scene and choose **预载预览素材**. The media worker prepares assets for both layouts and keeps one slot for up to 60 seconds. Preloading alone does not subscribe the programme to new capture devices or start the incoming media clock. The editor can already be previewing a selected device.

After **素材已预载** appears, review the preview, choose an effect and click **切到直播** or press F9. A changed scene, different device binding, expired slot or standby revision invalidates the match. Return to the exact approved preview if the slot is still valid, or cancel and preload again. A failed match disables the take. A new desk can see that another preload exists and must explicitly cancel it before reserving its own slot.

## Schedule one switch

Use [a scheduled mix recall](automatic-mix.md) to change the routes when a single automatic take starts. The confirmation names the selected mix. The plain schedule button keeps the current mixer.

Choose a trigger with the slot ready. Click **安排切场…**, review the target, effect and devices, then **确认自动切场**. Confirmation starts capture for the approved target so it can be checked before the switch. **The worker keeps the approved target and can take it after you close the window.** To prevent that, cancel the schedule and verify the result before leaving.

| Trigger | Clock and operator controls |
| --- | --- |
| **确认后计时** | Count programme time from the worker accepting the request. |
| [**指定时刻**](clock-takes.md) | Schedule a single local date and time up to 24 hours ahead. Check the UTC offset and allow time for device activation. |
| **计时器 #… 归零** | Follow the existing [countdown](scene-timers.md). The original start time is preserved. |
| **图层 #… 播完** | Wait for a non-looping media layer to reach its selected end. Pausing the layer suspends progress. |
| **图片轮播 #… 播完** | Follow the [finite slideshow](slideshow-automation.md). Pausing or changing pages affects the deadline. |

While armed, use **立即切入已安排场景** or **取消自动切场**. Editing the preview and pressing F9 cannot replace a scheduled target. Entering standby cancels the schedule. Returning to the show does not rearm it. A scene playlist and a single scheduled take cannot run at the same time.

**总览** shows each room's latest active schedule or playlist event. Choose [multiview](room-multiview.md) to see local programme pictures and control emergency standby. This summary comes from the local journal. It omits raw event text and scene titles. Missing events, invalid data or a heartbeat older than ten seconds suppress the plan. Open **直播中控** for current state and controls.

## Verification

The [room adapter](../apps/desktop/src/relay/switching.rs) keeps media preparation off the snapshot and emergency-control connection. A release racing a late load repeats the cancellation for that exact slot. Session IDs, scene versions and standby revisions bind the worker requests. The [room tests](../apps/desktop/src/relay/switching/tests.rs) use egui pointer and keyboard events, a packaged worker, isolated recordings, synthetic sources and local receivers. The [overview test](../crates/sessions/src/scene_plan.rs) exercises two simultaneous room leases and incomplete or stale journals.

Use PowerShell on Windows with FFmpeg installed at the example path or change it to your local directory.

```powershell
cargo test --locked --workspace -q -- scene_plan:: room_switch_ scenes::preload:: scenes::automation:: production::automation::
cargo xtask package-portable
$env:FFMPEG_BIN = (Resolve-Path target/interop/tools/ffmpeg/ffmpeg-9.0.2-essentials_build/bin).Path
$env:ORANGE_TEST_MEDIA_WORKER = (Resolve-Path target/portable-0.2.182/orange-media-worker.exe).Path
$prior = $env:LOCALAPPDATA
try {
    $dir = Join-Path $env:TEMP ([guid]::NewGuid().ToString())
    $env:ORANGE_OUTPUT_TEST_HOME = (New-Item -ItemType Directory -Path $dir).FullName
    $env:LOCALAPPDATA = $env:ORANGE_OUTPUT_TEST_HOME
    cargo test --locked --workspace --bin orange-streaming -q -- windows_room_switch_ --ignored --test-threads=1 --nocapture
    if ($LASTEXITCODE) { throw 'Room switch checks failed' }
} finally {
    $env:LOCALAPPDATA = $prior
}
```

These exercises do not verify live capture hardware, public accounts or remote playback. See the [operator guide](../packaging/windows/studio.md#安排下一次自动切场) and [development results](progress.md).
