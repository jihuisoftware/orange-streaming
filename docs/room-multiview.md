# Monitor several Windows rooms

Orange Streaming 0.2.163 adds an opt-in multiview to **总览**. Use it to check simultaneous programmes and put one room on standby without changing the selected room or pausing the other shows.

For scheduled room programmes on playout nodes, open [team multiview](team-multiview.md) in the team workspace.

## Operator workflow

1. Start recordings or broadcasts in two local Windows rooms. Return to **总览** and select **开启多房间监看**. The overview shows up to four running rooms per page. Use **上一组** and **下一组** for additional rooms.
2. Check the room number and title. Each tile shows the source, recording state and elapsed recording time. For each configured destination, check the platform, layout and sending status. Frame rate and media bitrate appear after the sender has reported them. A missing or stale send update leaves progress unconfirmed.
3. Scene programmes, full-screen actors and test signals show recent local programme thumbnails. A room producing both layouts can show both at once. The tiles have no audio playback. An external RTMP relay shows connection information and leaves playback and emergency switching to its upstream source.
4. Click **紧急遮挡** on the intended room. The tile discards its old pictures immediately. Wait for **备用画面 · 全部输出静音**. The worker applies the room's own standby settings. Other rooms keep their independent connections.
5. Before returning, check the room, scene and mix. Choose **进入中控** for the full controls. To return from the overview, click **恢复节目…**, verify the room name and select **确认恢复画面和声音**. Press Escape or **取消恢复** to stay covered. The confirmation expires when the session, standby revision or hidden scene version changes. A pending change, fallback or blocked source prevents return from the tile.
6. Uncheck **开启多房间监看** or leave the overview to release the tiles. Monitoring does not start or stop a broadcast. The worker's low-rate thumbnail request expires within two seconds of its last poll.

The pictures show local input to the encoders. [Clean recordings](studio-output.md) may omit layers, and the actual viewer experience still requires independent confirmation. The programme pixels can contain sensitive information even though the monitor response omits editable text, media paths and account details. The overview is for the current Windows user's local rooms. Independent studio rooms and supervised team sessions remain in their own workspaces.

## Protect a clean-only layout

A room may publish in landscape and simultaneously record a clean portrait layout. The portrait recording can contain information hidden under the public graphics. The overview now labels that layout and shows only the landscape thumbnail. Open **直播中控** in the room itself to inspect the clean picture. An ordinary recording-only room still has a thumbnail. Where a public feed and a clean recording share a layout, the public composition remains visible.

A pending [output mask](output-masks.md) or capture cover temporarily withholds the pictures. After the change, the worker and desk reject any earlier programme sample. A layer placement, visibility edit, media cue, cut or standby change also advances the minimum accepted sample. The overview polls periodically. Allow time for the next response. Anything already seen, captured by a screen recorder or delivered to an external viewer cannot be recalled.

The current worker applies these restrictions even to earlier overview clients. The current desk requests the picture policy explicitly. When a previous worker only supports the original status reply, the desk omits its thumbnails and retains compatible room status and emergency controls. Use matching builds for pictures. The restricted response carries no mask coordinates, layer names, draft text or paths.

## Session boundaries

- The [room list](../crates/sessions/src/lib.rs) supplies a room number and the current session identity. A [per-room probe](../apps/desktop/src/relay/multiview/wire.rs) reads the already assigned loopback port and protected identity from the existing room database. It opens the database read-only and does not select rooms, allocate ports or create keys.
- The [worker](../apps/media-worker/src/room_monitor.rs) checks the controller, session and room. It returns [a limited report](../crates/program/src/room_monitor.rs) for programme pictures and health. It never requests a recording comparison or an audio monitor. The normal live desk retains its own refresh policy.
- Each visible room has at most one in-flight read. Nominal polling is twice a second. The [tile](../apps/desktop/src/relay/multiview.rs) discards failed or stale reads. It rejects future-dated pictures, pictures at least three seconds old, images preceding a cut or standby change, and malformed JPEGs. Session changes discard pending confirmation, cached images and the previous controller.
- Cover and restore use a separate request. The operator's choice is checked against the current session and standby state again before dispatch. Return also checks the hidden scene version. A receipt is followed by a fresh state check for the applied output sample. If a control fails, open the full desk and check the programme before trying again.

## Reproduce the Windows checks

Use a fresh PowerShell session with the local worker build, FFmpeg and access to the current Windows user's data protection service. The test creates a disposable profile and temporary local identities. It needs no platform account, physical camera, microphone or AI model.

```powershell
cargo test --locked --workspace -q -- room_monitor:: multiview:: scene_plan::
cargo xtask package-portable
$env:FFMPEG_BIN = (Resolve-Path target/interop/tools/ffmpeg/ffmpeg-9.0.2-essentials_build/bin).Path
$env:ORANGE_TEST_MEDIA_WORKER = (Resolve-Path target/portable-0.2.188-room-privacy/orange-media-worker.exe).Path
$prior = $env:LOCALAPPDATA
try {
    $dir = Join-Path $env:TEMP ([guid]::NewGuid().ToString())
    $env:ORANGE_OUTPUT_TEST_HOME = (New-Item -ItemType Directory -Path $dir).FullName
    $env:LOCALAPPDATA = $env:ORANGE_OUTPUT_TEST_HOME
    cargo test --locked --workspace --bin orange-streaming -q -- windows_wall_ --ignored --test-threads=1 --nocapture
    if ($LASTEXITCODE) { throw 'Windows room multiview checks failed' }
} finally {
    $env:LOCALAPPDATA = $prior
}
```

The [tests](../apps/desktop/src/relay/multiview/tests.rs) drive the tile controls with pointer events. They inspect the four displayed thumbnails, decode two recordings and four loopback RTMP receivers, and exercise a restart on the same room address. A separate check verifies recording pause and resume. The [privacy test](../apps/desktop/src/relay/multiview/tests/privacy.rs) opens a real clean-only thumbnail on the desk, checks the wall, changes the public mask and polls both versions of the report. It decodes the public receiver file and the private recording separately. See [Windows instructions](../packaging/windows/studio.md#多房间监看与紧急遮挡) and [development results](progress.md).
