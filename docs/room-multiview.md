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

## Find a missing track or an active warning

On the Windows wall, read the per-destination line separately from the content warnings. Both are local observations. Check the platform player before confirming that viewers can see and hear a show.

| Observation | What to check |
| --- | --- |
| **音画发送中** | Both tracks have sent media within three seconds. Silent samples and a black frame still count as packets. |
| **等待首个音频包** or **等待首个视频包** | One track has started. The other has not yet sent a packet on this connection. |
| **音频超过 3 秒未发包** | Check the audio source and the upstream AAC track for a relay. The video connection may still be active. |
| **视频超过 3 秒未发包** | Check the encoder, upstream video source and keyframes. Audio packets can still arrive. |
| **音画超过 3 秒未发包** | Both delivery clocks have stalled. Check connectivity, the producer and the receiver. |
| **有发送进度 · 轨道待确认** | The worker reports recent delivery but did not supply individual track clocks. Check the full console. |

The wall adds the age of its own reading to each packet clock. A new connection starts with new clocks. A disabled or reconnecting output shows its connection state. The count at the top of the current page lists affected rooms, interrupted destinations and unacknowledged content warnings. One destination with two missing tracks counts once. It does not include rooms on hidden pages.

### Check a content warning

1. In each room's full console, enable [silence warnings](silence-watch.md) for the intended mixes and [picture warnings](picture-watch.md) for the layouts that should be moving. Checks start off. Use black-only detection for a static slide.
2. Return to **总览** and enable the wall. Check the room name, mix or canvas, duration and incident number. The stream mix can serve multiple destinations. A recording warning is separate. The overview receives aggregate incident details only. It never requests the recording's audio or private picture.
3. Check the source and the actual output. Select **知道了** beside the affected warning to acknowledge that one incident. The duration remains visible until recovery. This does not change faders, mute settings, picture visibility, recording or publication. An interruption of packet delivery clears when fresh packets arrive and cannot be acknowledged.
4. If the session, incident or watch revision has changed, review the latest reading. The desk rechecks the worker before sending a single acknowledgement. It never retries a write after a lost response. Emergency standby stays available during this check.

A paused recording drops its content warnings. A new silence after resume gets a new incident number. Standby hides content warnings until the programme returns. External RTMP relays report packet clocks only. Previous worker versions can provide fewer details. The wall preserves compatible thumbnail and standby controls when negotiating older formats.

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
$env:ORANGE_TEST_MEDIA_WORKER = (Resolve-Path target/portable-0.2.188-room-health/orange-media-worker.exe).Path
$prior = $env:LOCALAPPDATA
try {
    $dir = Join-Path $env:TEMP ([guid]::NewGuid().ToString())
    $env:ORANGE_OUTPUT_TEST_HOME = (New-Item -ItemType Directory -Path $dir).FullName
    $env:LOCALAPPDATA = $env:ORANGE_OUTPUT_TEST_HOME
    cargo test --locked --workspace --bin orange-streaming -q -- windows_wall_ --ignored --test-threads=1 --nocapture
    if ($LASTEXITCODE) { throw 'Windows room multiview checks failed' }
    $env:ORANGE_TEST_PROGRAM_WORKER = $env:ORANGE_TEST_MEDIA_WORKER
    cargo test --locked -p orange-media-worker --test interop -- corrected_idr_and_track_stalls --ignored --nocapture
    if ($LASTEXITCODE) { throw 'Per-track delivery check failed' }
} finally {
    $env:LOCALAPPDATA = $prior
}
```

The [alert test](../apps/desktop/src/relay/multiview/tests/health.rs) sends silent audio and static colour to two receivers, acknowledges individual issues and checks pause, resume and standby. The [relay test](../apps/media-worker/tests/interop/avc_ingest.rs) interrupts video and audio separately, then checks the overview against live delivery and the decoded recordings.

The [tests](../apps/desktop/src/relay/multiview/tests.rs) drive the tile controls with pointer events. They inspect the four displayed thumbnails, decode two recordings and four loopback RTMP receivers, and exercise a restart on the same room address. A separate check verifies recording pause and resume. The [privacy test](../apps/desktop/src/relay/multiview/tests/privacy.rs) opens a real clean-only thumbnail on the desk, checks the wall, changes the public mask and polls both versions of the report. It decodes the public receiver file and the private recording separately. See [Windows instructions](../packaging/windows/studio.md#多房间监看与紧急遮挡) and [development results](progress.md).
