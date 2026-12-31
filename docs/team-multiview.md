# Monitor scheduled team shows

From Orange Streaming 0.2.164 the team desktop can monitor several programmes without opening or changing their room drafts. Use a matching desktop, service and playout build. The 0.2.189 service uses [schema 27](team-alerts.md). The wall shows unresolved [audio and video delivery alerts](team-audio-alerts.md) for each live generation separately from its connection count. The alert inbox works even when programme previews are disabled. The [local Windows overview](room-multiview.md) remains separate.

## Use the team workspace

1. Connect **团队工作台** to the service with your own membership. Enable **开启团队多房间监看**. The active page follows up to four schedules and eight programme thumbnails. Use **上一组直播** and **下一组直播** to change pages.
2. Match the frozen title, room number, schedule number and execution generation. Each show reports its scheduled end in UTC and the latest sending and retry counts reported by the node. A restart or transfer changes the execution generation. A missed heartbeat removes the pictures. An unavailable node or pending transfer may temporarily leave a tile without pictures.
3. Check the landscape and portrait layouts the route actually produces. Hover over a picture to see its programme time. These are silent, pre-encode thumbnails. They can contain captions and any private information that is visible on air. Check platform playback separately.
4. For a scene show, operators and administrators can choose **切到静音备用场景** or **切到静音暂停画面** on one tile. The other rooms continue independently. A queued request does not prove that the node switched. Wait for the new picture and state.
5. Review the primary programme and its audio before using **恢复主场景…**. When the node supports [controlled media return](team-media-fades.md), choose the held gain, keep the media silent or fade it in. Choose **确认恢复主场景** only after checking that selection. Escape or **取消恢复** leaves the room on standby. The full team console still provides programme, presenter and audience controls.
6. Disable the monitor when finished. This drops its subscriptions and textures. It neither stops a booking nor releases a playout lease. A node may keep producing thumbnails for up to four seconds after the last request. Other active viewers can keep the same previews in demand.

## Membership and execution boundaries

- Members with the viewer role see the programme and aggregate status. They receive no switch controls. The service [authorizes each request](../apps/team-server/src/store.rs) and determines the team from the membership. It checks operator or administrator rights again for live cues. Revocation clears access on the next authorization check.
- The [multiview query](../apps/team-server/src/control/multiview.rs) reads schedule rows for the authorized team only. The page cursor is a schedule number. An image cursor contains the schedule, generation, layout and programme sample. It can suppress an unchanged image for a row already on the page. It cannot add another row or request another team's preview.
- The [preview service](../apps/team-server/src/preview.rs) checks the publisher lease and heartbeat. During a scene switch, the service suppresses pictures until the node acknowledges the new boundary. Images before that boundary cannot reappear after a switch. The [desktop](../apps/desktop/src/team/wall.rs) removes frames after three seconds, including the time taken by the request. An unchanged response cannot extend a picture's lifetime.
- The [control queue](../apps/team-server/src/control.rs) already checks the schedule, generation, scene revision and source availability. The desk invalidates an outstanding return review when the room generation, scene, media revision or return capability changes. A failed control request needs a fresh check at the node.
- The monitor page omits stream URLs, keys, draft scripts, chat, file paths and device bindings. The existing team audit records scene and media return operations.

## Reproduce the Windows integration test

Use the repository root and a new PowerShell session. The test launches a disposable PostgreSQL database, the local service, three logical playout workers, two desktop test processes and loopback FFmpeg receivers. Use the actual local PostgreSQL and FFmpeg binary directories if they differ from the example. The test does not require platform credentials or a physical capture source.

```powershell
cargo test --locked --workspace -q -- multiview:: team::wall::
cargo xtask package-portable
$env:ORANGE_TEST_PG_BIN = (Resolve-Path target/postgres-tests/pgsql/bin).Path
$env:ORANGE_TEST_TEAM_SERVER = (Resolve-Path target/portable-0.2.189/orange-team-server.exe).Path
$env:ORANGE_TEST_REPLY_TOOLS = (Resolve-Path target/interop/tools/ffmpeg/ffmpeg-9.0.2-essentials_build/bin).Path
$build = cargo test --locked --workspace --bin orange-streaming --no-run --message-format=json
if ($LASTEXITCODE) { throw 'Desktop test build failed' }
$desk = @($build | ForEach-Object { $_ | ConvertFrom-Json } | Where-Object {
    $_.target.name -eq 'orange-streaming' -and $_.executable -and $_.profile.test
})
if ($desk.Count -ne 1) { throw 'Expected one desktop test executable' }
$env:ORANGE_TEST_TEAM_WALL_DESK = $desk[0].executable
cargo test --locked --workspace --test tenancy -q -- postgres_team_multiview_tracks_two_rooms_and_transfer --ignored --test-threads=1 --nocapture
if ($LASTEXITCODE) { throw 'Team multiview integration failed' }
```

The [service exercise](../apps/team-server/tests/tenancy/multiview.rs) and [desktop tests](../apps/desktop/src/team/wall/tests.rs) check two live rooms, four layouts, a per-room return with media fade, a node transfer, viewer revocation and a separate team's empty response. See the [operator instructions](../packaging/windows/team-service.md#团队多房间监看) and [development results](progress.md). Separate physical nodes, prolonged operation, public viewers and native macOS execution remain open.
