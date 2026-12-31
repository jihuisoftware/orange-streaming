# Team alert inbox

Orange Streaming 0.2.165 adds persistent operational alerts to the team workspace. A running team HTTP service samples schedules even when the desktop is closed and multiview is off. This version does not send messages to outside services.

## Deployment

The 0.2.189 development preview uses schema 27. [Audio alerts](team-audio-alerts.md) extend the [original alert tables](../apps/team-server/src/alerts.sql) after [rescheduling](rescheduling.md). Follow the [maintenance procedure](team-upgrades.md) before connecting a service. Back up PostgreSQL and route files, schedule an off-air window and deploy matching desktop, service and node binaries. Rollback requires restoring the matching backup and software. Local studio and Windows room data remain separate.

The migration enrolls existing live and future schedules. It does not reconstruct past alerts for shows that finished before the upgrade. New schedules enter the watch list in the booking transaction. A running HTTP service is needed for ongoing observation. Starting a worker alone does not start the sampler.

## Handle an alert

1. Connect to **团队工作台**. The **团队告警** header shows unacknowledged and active counts across the current team, independent of the selected draft and monitor page. The desktop refreshes about every four seconds while the workspace is open.
2. Expand the header. **待确认** includes recovered incidents nobody has yet acknowledged. **仍在发生** includes active incidents a colleague has already seen. **全部记录** shows both. Use the page controls to inspect older entries. Times are UTC. Match the room, schedule, generation and affected destination before acting.
3. Viewers can inspect records. Operators and administrators can select **确认知悉** to record who saw the alert and when. Acknowledgement never retries a destination, releases standby or changes the sender lease. Use [team multiview](team-multiview.md) or the room console to investigate and act.
4. Check the outcome separately. A recovered source may still be on standby until the operator confirms return. A replacement generation and an ended show are recorded separately from recovery. The same fault after recovery creates a new alert.
5. A stale sampler warning means there has been no recorded complete sweep in the last ten seconds. Check service health and the database. A connection failure clears the cached page. An empty or stale page cannot establish that a remote viewer is receiving the programme.

Select **复盘本场** on an incident or **告警复盘** on its schedule for the [timeline and CSV report](alert-review.md). The desktop keeps the snapshot fixed until you refresh it.

## Detection rules

The [sampler](../apps/team-server/src/alerts.rs) starts another pass about a second after the previous pass. A transaction processes up to 128 due schedules. Multiple service instances serialize each batch on a transaction-scoped advisory lock. The sampler updates the alert tables without changing media state, bookings or leases. Its [query](../apps/team-server/src/alerts/scan.sql) uses a single statement snapshot per batch.

| Observation | Condition | Follow-up |
| --- | --- | --- |
| Late start | The initial queued or starting show is at least 15 seconds past its scheduled start. | Check route readiness, node availability and capacity. |
| Node interruption | An active generation loses its lease or is waiting for unplanned takeover. An earlier generation with a recorded interruption or expired lease can also be detected after replacement. | Check the new generation and [verify recovery](recovery.md). A planned transfer alone does not count as node loss. |
| Destination problem | A target reports retrying or stopped, or remains in connection, input or keyframe wait ten seconds after the run began. | Inspect the route and receiver. Once ready, [retry just this output](team-retry.md). |
| Video progress missing | A sending lane reports video older than three seconds, or reports no frame age after the first ten seconds. | Check the sender and viewer independently. A new sending observation with a video age from zero to three seconds can clear the incident. |
| Audio progress missing | A sending lane with per-track clocks reports audio older than three seconds or has not sent audio after three seconds on that connection. | Check the audio path and player. Only a current audio reading between zero and three seconds can mark the incident recovered. |
| Stale node status | A live sending generation at least ten seconds old has no control report in the last ten seconds. | Check telemetry. Stale readings cannot clear a destination or protected-source incident. |
| Protected source lost | The latest scene status identifies an unavailable protected input. | Check the original input at its node. Confirm programme return separately. |
| Terminal failure | A show fails, is interrupted at end or misses its start entirely. | The alert starts in the ended state and remains available for acknowledgement. |

A short-lived fault between observations can be missed. The service does not infer whether video was delivered to a public player. A stopped or disconnected service cannot observe transient events in its absence. The durable record contains identifiers, a constrained destination label, event kinds, outcomes and timestamps. It excludes route URLs, keys, drafts, viewer text and frames.

## Service contract

Use the existing authenticated team API. Membership is checked for each request. An `alerts` read can specify `filter` as `unread`, `active` or `all` and an optional exclusive positive `before` ID. Each page contains up to 32 entries in descending ID order. The counts apply to the full team. `acknowledge_alert` accepts the exact occurrence ID. The first operator receives credit, a repeat by that member is idempotent and a competing acknowledgement gets a conflict. The audit records the occurrence once. A different team's ID is treated as absent.

## Reproduce on Windows

Use a disposable profile with PostgreSQL tools, FFmpeg and the prior portable service. The [integration fixture](../apps/team-server/tests/tenancy/alerts.rs) creates a temporary database, performs the upgrade there and starts local receivers. The [desktop test](../apps/desktop/src/team/alerts/tests.rs) drives the actual alert controls with pointer events.

```powershell
cargo test --locked --workspace -q -- alerts::
cargo xtask package-portable
$env:ORANGE_TEST_PG_BIN = (Resolve-Path target/postgres-tests/pgsql/bin).Path
$env:ORANGE_TEST_REPLY_TOOLS = (Resolve-Path target/interop/tools/ffmpeg/ffmpeg-9.0.2-essentials_build/bin).Path
$env:ORANGE_TEST_OLD_TEAM_SERVER = (Resolve-Path target/portable-0.2.188-room-health/orange-team-server.exe).Path
$env:ORANGE_TEST_TEAM_SERVER = (Resolve-Path target/portable-0.2.189/orange-team-server.exe).Path
$built = cargo test --locked --workspace --bin orange-streaming --no-run --message-format=json
if ($LASTEXITCODE) { throw 'Desktop test build failed' }
$desk = @($built | ForEach-Object { $_ | ConvertFrom-Json } | Where-Object {
    $_.target.name -eq 'orange-streaming' -and $_.profile.test -and $_.executable
})
if ($desk.Count -ne 1) { throw 'Expected one desktop test executable' }
$env:ORANGE_TEST_TEAM_WALL_DESK = $desk[0].executable
cargo test --locked --workspace --test tenancy -q -- postgres_team_alerts_persist_acknowledgement_and_recovery --ignored --test-threads=1 --nocapture
if ($LASTEXITCODE) { throw 'Alert checks failed' }
```

The fixture actually stops and reconnects a local receiver. Separate synthetic database records exercise stale status, missing video, protected-source loss, generation replacement and pagination. See the [operator guide](../packaging/windows/team-service.md#团队告警与处理记录) and [development results](progress.md).
