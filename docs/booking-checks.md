# Checking a team booking

Orange Streaming 0.2.108 adds an optional preflight check for a saved room revision. It answers two separate questions. Would the proposed booking conflict with the current calendar or policy? Which workers report the capabilities to start this primary programme now?

For several dates, use [daily or weekly team bookings](booking-series.md). The desk checks all proposed slots and monthly reservations before offering batch submission.

For maintenance of an existing node, [inspect the affected shows and alternate nodes](node-maintenance.md) using the versions already booked.

## Operator workflow

1. Open **团队工作台** as an operator or administrator and select a saved room. Choose **查看或刷新开停播排期**. Select a route, start time and duration. **立即开播** uses the service clock when the request reaches the server.
2. If the programme includes a presenter, optionally enter one exact local model tag in **问答模型（可选）**. Leave it empty for an ordinary scene.
3. Click **检查排期条件**. Review the effective window, output count, existing peak concurrency, estimated additional reservation and any conflicts. The output conflict message never names the other room, team or destination.
4. Expand **逐个核对执行端**. Look for a worker with all required capabilities. If two processes on the same host have different voices or capture grants, they appear as separate entries. Check how many distinct nodes are represented. Multiple processes on one node can go offline together.
5. Edit the settings and check again if needed. A change of room, revision, route, time, duration or model tag invalidates the previous result. After 15 seconds a warning recommends refreshing the snapshot.
6. To proceed, click **提交已保存版本 … 的播出排期**. This is the step that reserves resources. The existing booking path remains available without a check. The check neither grants a lease nor guarantees future availability.

## Reading the result

| Finding | What it means |
| --- | --- |
| Room or destination overlap | The proposed half-open interval intersects a queued, starting, sending or stopping booking. A booking can start exactly when the preceding one ends. |
| Team capacity | The existing peak inside the window already reaches the configured limit. Shorten or move the window, or review the limit with an administrator. |
| Budget | The estimate uses the team's current rates, output count and per-show model allowance. It rounds the time charges up to the next whole fen and uses the UTC month of the effective start. A hard limit blocks an over-budget booking. A warning-only policy still allows it. |
| Room content | The service checks the saved presenter version, scene compatibility and frozen rundown. A graphics-only scene omits unrelated presenter material. |
| Package storage | The service checks actor payload length and the order, continuity and combined length of stored scene chunks. For same-length substitutions use the [full package check](#verify-a-saved-rooms-packages). Full digest checks and media loading still happen at playout. |
| Worker availability | The service checks the route, heartbeat, maintenance policy, active runner and node slot availability. A missing heartbeat means the reported capabilities are no longer current. |
| Capture and voice | For protected capture, the scene protocol, grant and any named voice must be present on the same execution process. A node's aggregate list of voices cannot prove this. A grant does not prove that the device can still be opened. |
| Model tag | An eligible worker can report the tag as present, missing, unavailable, stale or unconfigured. A tag check cannot verify inference quality, warm-up time or GPU headroom. |

A missing primary candidate is operational information. Future availability can change. Scene and capture admission checks, overlap, capacity and budget are checked again by the server at submission. A model check by itself leaves dispatch unchanged. Starting with 0.2.109, operators can [opt in for a single booking](model-dispatch.md). The node and media worker still run their normal startup checks and [recovery procedures](team-scenes.md).

## Verify a saved room’s packages

After selecting **a saved room** as an operator or administrator, choose **校验已保存素材包**. A scan reads all selected primary, backup and team actor bytes, including an actor selection the current scene may not use. The local desk remains available during the scan. **取消校验** drops the local request and its result. Changing the room, its revision or the active membership clears the report. Check again after restoring data. A missing row means that package was not selected.

The server opens a read-only database snapshot. It checks scene chunk numbers, individual lengths and the SHA-256 digest over the entire ordered stream. A scene page holds at most four 1 MiB parts. PostgreSQL hashes the stored actor bundle directly. The result distinguishes missing data, changed contents and invalid version metadata. No asset bytes, filenames, model tags, routes or endpoints enter the response.

For a saved room, the authenticated `POST /v1/team/package-check` endpoint accepts team ID, room ID and revision. It resolves each package from that room. The membership lock is released before scanning. A fresh transaction rechecks the operator and room after every 32 full scene chunks and before returning the report. At most two scans run per service process, each with a 15-minute time limit. A proxy may need the new route and a suitable timeout. Use matching service and desktop builds.

A scan reads the current selection without changing a booking, starting a node or reserving capacity. It cannot verify the route's default actor on a node, physical device access, decoding or playback. Use the [queued show check](#recheck-a-queued-show) for a previously booked version. The quick scheduling check and the worker's own integrity checks still apply.

## Recheck a queued show

Use **团队工作台 → 查看或刷新开停播排期** as an operator or administrator. Locate the exact occurrence and choose **复查待播场次 #…**. The button is available before the first worker claim. Use it after an editor changes the room, a server is restored, or a worker goes offline.

- The package scan follows the primary scene, silent backup and team actor frozen at booking. A newer room draft does not replace them. A show using a route's default actor has no team actor package to scan. The desk still checks which execution processes advertise that actor version.
- After scanning, the service checks fresh heartbeats, drain status, free slots, running processes, scene protocol, capture grants, voice and preferred model for that booking. A worker must meet the requirements itself. Two matching processes on one node count as one node. A model preference is reported separately and does not veto an otherwise eligible process.
- An unavailable voice or an occupied process can leave a booking with no matching worker. Review the reasons alongside the package results. If the room now uses different assets, a successful room check cannot clear an error in a frozen show. Fix the stored version or make a separate booking decision. The scan changes no bookings, leases or charges.
- The storage and worker timestamps refer to separate observations. Recheck after changes. The desk flags worker readings after 15 seconds. No current worker count guarantees availability at the future start time, valid platform credentials or functioning equipment.

The optional `booking` object contains `id`, `route`, `time_revision`, `starts` and `ends`. Use the booking's room revision in the outer request. The service checks the role and exact queued occurrence again before replying. Cancellation, claim or rescheduling invalidates an outstanding result, including a move away and back to the original time. Older saved-room requests continue to work unchanged. Use matching builds for this check.

### Reproduce locally

Use a disposable PostgreSQL cluster and a matching packaged service. The fixture creates its own database and injects faults only into that database.

```powershell
$env:ORANGE_TEST_PG_BIN = (Resolve-Path target/postgres-tests/pgsql/bin).Path
$env:ORANGE_TEST_TEAM_SERVER = (Resolve-Path target/portable-0.2.185-booking-check/orange-team-server.exe).Path
cargo test --workspace --locked --test tenancy -- postgres_saved_package_check_is_read_only_and_scoped postgres_queued_check_uses_frozen_packages_and_current_nodes --exact --ignored --test-threads=1 --nocapture
```

To include an operator click through the desktop, set `ORANGE_TEST_PACKAGE_DESK` to the matching compiled `orange_streaming` test executable. The fixture verifies all three selected versions, changes bytes without changing package length, removes and renumbers chunks, and downgrades the member while a scan is waiting for its first page. The queued case adds a real booking, changes the draft, simulates two workers on one host, tests a missing voice, reschedules twice and cancels while a scan waits for package data.

## Node configuration and upgrade

Back up the team database and route configuration before upgrading. Deploy the service, desktop and playout nodes together. Schema 26 adds [booking time revisions and calendar browsing](rescheduling.md). Schema 25 adds [team alerts](team-alerts.md). Schema 24 adds [answer stop receipts](team-withdrawals.md). Schema 23 adds [team answer history](team-answer-history.md). Schema 22 adds [shared reply review](team-replies.md). Schema 21 adds [shared question ordering](comment-shortlists.md). Schema 20 records [playback after recovery](recovery.md). Schema 19 adds [planned node transfers](node-transfers.md). Schema 18 records the booking preference and decision per generation. Schema 17 adds [a table for model checks](../apps/team-server/src/model_checks.sql). Removing a worker registration also removes its report. Older deployments require their matching pre-upgrade backup for rollback. See the [deployment handbook](../packaging/windows/team-service.md#升级和备份).

Model discovery is off by default. To opt in, add `"preflight_models": ["demo:3b"]` at the top level of the private route configuration and restart that route. Replace the example with up to 32 distinct local tags. This field does not change the route fingerprint.

The [node task](../apps/team-server/src/playout/models.rs) reads the local Ollama tag list from `127.0.0.1:11434` independently of lease renewal. It uses no proxy, follows no redirects, limits response size to 512 KiB and times out after two seconds. It refreshes approximately every 30 seconds. The database receives the configured tags and the matching local subset. The full inventory, remote entries and provider error bodies stay out of the report. A failed probe differs from a successful empty result. Reports older than 90 seconds are stale. A desktop request cannot supply a probe address or start a model.

## API contract

Send an authenticated request to the existing team endpoint. The caller must be an operator or administrator in the room's team.

```json
{
  "operation": "check_booking",
  "check": {
    "room": 7,
    "revision": 4,
    "route": 11,
    "start": 0,
    "duration_secs": 1800,
    "model": "demo:3b"
  }
}
```

The response uses `result = booking_check` with [structured data](../crates/program/src/team/preflight.rs). It includes the inspected parameters, server time, effective interval, issues, estimates and worker observations. It omits target hashes, stream credentials, scripts, voice IDs, operating-system handles and runner IDs. The check does not allocate a booking request ID, append an audit entry, reserve budget or acquire a target lock. Changes in availability can occur during and after inspection. The [booking service](../apps/team-server/src/schedule.rs) reuses the [source and calendar rules](../apps/team-server/src/schedule/preflight.rs), then serializes the actual reservation under the existing team and destination locks.

## Reproduce the checks

Run `cargo test --locked --workspace` for the protocol, desktop controls and local mock model tests. For the integration fixture use disposable PostgreSQL tools, the prior 0.2.177 service and the current package. The test creates its own password-protected loopback cluster. Never pass it production data.

```powershell
$env:ORANGE_TEST_PG_BIN = (Resolve-Path -LiteralPath target/postgres-tests/pgsql/bin).Path
$env:ORANGE_TEST_OLD_TEAM_SERVER = (Resolve-Path -LiteralPath target/portable-0.2.177/orange-team-server.exe).Path
$env:ORANGE_TEST_TEAM_SERVER = (Resolve-Path -LiteralPath target/portable-0.2.182/orange-team-server.exe).Path
cargo test --workspace --locked --test tenancy -- postgres_membership_revocation_and_draft_isolation --exact --ignored --test-threads=1 --nocapture
```

The [fixture](../apps/team-server/tests/tenancy/preflight.rs) uses synthetic worker capabilities and stored package metadata to check split grants, missing chunks, model states, pricing and time-window conflicts. It also starts two local playout supervisors with different logical node names. No show is assigned to those processes. The listener must see no connection. Physical node isolation, actual device permissions, live model availability and real platform acceptance remain separate checks.

To include the local scene failover exercise, set these two variables before running the same test command. It starts separate loopback receivers and deliberately stops a test worker. The isolated database is disposable. The scene test verifies the uploaded primary and backup package lengths before booking, then checks switching, takeover and the fallback for a corrupted package.

```powershell
$env:ORANGE_TEST_SCENE_TOOLS = (Resolve-Path -LiteralPath target/interop/tools/ffmpeg/ffmpeg-9.0.2-essentials_build/bin).Path
$env:ORANGE_TEST_SCHEDULE_EVIDENCE = (New-Item -ItemType Directory -Path "target/interop/booking-$([guid]::NewGuid())").FullName
```
