# Return to a live layout

In the studio or a local Windows scene room, keep up to four shots for the current scene visit. Use the matching desktop and media worker. A recording-only rehearsal is sufficient. These controls also work with a scene containing a 2D, GLB or VRM presenter.

## Switch between an opening shot and a demonstration

1. Open **现场布局** and expand **本次出场的布局记忆**. With the opening shot on air, choose **保存布局 A…** and **确认保存布局 A**. Finish or discard any unsent layout edits first.
2. [Move and fade](live-placement.md#move-and-fade-on-the-same-frame) a presenter into the lower right in landscape and the upper left in portrait. Apply the change, then save B. The current destination is marked **当前**. Saving during a move captures the end position and target strength.
3. Set the movement duration or choose **立即到位**. Choose **调用布局 A…**. Inspect the diagram and the changes listed for each layer and canvas. Restoring a higher strength may reveal a hidden source. A smaller rectangle may expose content behind it. Choose **取消记忆操作** to leave the output alone.
4. Choose **确认调用布局 A**. Check the programme and [clean recording](clean-recording.md) in the [output monitor](output-monitoring.md). Repeat with B. The worker changes the differing targets together on the next eligible programme frame. A recall can also change only strength or only position.
5. To reuse an occupied slot, select **覆盖布局 A…** while a different shot is current. To free it, choose **清除布局 A…**. Both require confirmation. Saving, replacing and clearing leave the picture and audio untouched.

## What a shot contains

Each slot keeps the target rectangle or original animation mode and the picture strength of every adjustable view. An animated layer in original mode follows the running scene clock when recalled. A recall restores saved strength even after an independent fade. For an ordinary undo, use **撤回上次布局** for moves or **现场图层** for a strength-only edit.

The [worker](../apps/media-worker/src/scenes/levels/placement/memory.rs) owns the slots. They survive closing and reopening the desk while the same programme continues. Switching scenes or ending the session discards them. A saved scene or exported package never receives a slot. No source image, device address, media path, audio route, caption or private text is stored. Existing source masks, locks and recording exclusions still apply.

The [desk review](../apps/desktop/src/production/scene_levels/placement/memory.rs) and worker [compute the same changes](../crates/program/src/scene/live_layers/placement/memory.rs). A stale scene visit, standby generation, layout, strength or memory revision invalidates the request. Standby before the next frame cancels a queued recall. History contains the resulting picture events, including paired timestamps when both kinds of change apply. Slot management creates no picture events. External relay, supervised shows and older workers do not offer this control.

## Local checks

Use a fresh PowerShell session with a matching portable directory. Adjust the FFmpeg location as needed.

```powershell
cargo test --workspace --locked -- layout_memory
$env:FFMPEG_BIN = (Resolve-Path target/interop/tools/ffmpeg/ffmpeg-9.0.2-essentials_build/bin).Path
$env:ORANGE_TEST_PROGRAM_WORKER = (Resolve-Path target/portable-0.2.185-layout-memory/orange-media-worker.exe).Path
$env:ORANGE_TEST_MEDIA_WORKER = $env:ORANGE_TEST_PROGRAM_WORKER
$env:ORANGE_OUTPUT_TEST_HOME = (New-Item -ItemType Directory -Path (Join-Path $env:TEMP ([guid]::NewGuid()))).FullName
$env:LOCALAPPDATA = $env:ORANGE_OUTPUT_TEST_HOME
cargo test --workspace --locked --bin orange-streaming -- layout_memory --ignored --test-threads=1 --nocapture
cargo test --workspace --locked --test interop -- layout_memory --ignored --test-threads=1 --nocapture
```

The studio test reattaches the desk and decodes a private recording. The room test uses two loopback receivers. The worker test saves the second layout before a move finishes, interrupts the move with A and immediately restores B after the reversal. It compares both local receivers and the clean recording at 25 and 30 fps and checks that both subsequent scene visits start with empty slots. No test needs a public account or a capture device.
