# Check the impact of maintaining a team node

Use this read-only check before draining a logical node. It works with the matching team service and desktop on database schema 26. It never changes maintenance policy, moves an output or makes a reservation.

## Operator procedure

1. Sign in as a team administrator. Open a room and refresh **查看或刷新开停播排期**. Expand **播出节点与维护** and click **检查维护影响** next to the node you plan to service.
2. Verify the node, team policy and time. The report includes all rooms in your team with routes on that node. Other teams sharing the machine need their own checks. An empty result does not establish that the entire machine can be shut down.
3. Review sending shows first. The report tries to give each sending show a different spare node. Investigate shared candidates, missing voice or capture capability, stale leases, unsupported supervisors and transfers already in flight. A listed show may need to finish on its original node.
4. Check the next 24 hours for bookings on the registered routes. Queued shows generally have no assigned host. Their alternatives reflect present availability. Review the [booking checks](booking-checks.md) separately for time conflicts and costs.
5. **刷新维护检查** requests a fresh snapshot. After 15 seconds the desk hides suggestions. **定位本场** opens that schedule in the current room. For another room, use the room number in the report. Changing room, losing administrator access or observing a new node policy revision discards the report.
6. When ready, separately drain the node for this team. A drain prevents new claims and leaves active publishers running. For each approved move, [check and confirm the transfer](node-transfers.md), then verify the replacement and every destination. A planned move interrupts all outputs of that show.

## How to read coverage

- Current entries include starts, live publishers, stopping shows, stale owners and incoming or outgoing handoffs. The queued section includes unexpired bookings starting before the 24-hour boundary, including those waiting for recovery. The current section sorts by end time, the queue by start time. Each section shows at most 128 entries and reports its full count. When truncated, the suggestions cover only the displayed shows.
- Candidates use the frozen booking. The service checks the route, heartbeat, maintenance flag, node capacity and whether the worker is idle. Scene protocol, capture binding, actor version and speech requirements must all hold on one worker. A preferred model is reported separately. A future booking can use a suitable worker that does not support live transfers.
- The report excludes the selected node and destinations already handling a known transfer in this team. Two workers on the same node count once. For sending shows, a maximum matching finds how many can have **distinct** alternate logical nodes. For example, if one show can use B or C and a second can use only B, the desk suggests C for the first and B for the second. A shared node may have extra slots. This check intentionally gives it only one recommendation to keep the suggested shows apart.
- Capacity includes live use by other teams. No other team's shows or runner names are returned. Logical node names cannot prove physical independence. The report cannot verify camera availability, actual decoding, model performance, platform acceptance or future slot availability. A node capable of serving only a recovery slate may still be useful for [unplanned recovery](team-scenes.md).

## Local verification

Use an isolated PostgreSQL installation and FFmpeg directory on Windows. The test creates a disposable database and two teams. No existing database, physical device or platform login is needed. The full transfer case runs local supervisors and two loopback receivers. The desktop fixture exercises the real calendar controls.

```powershell
$env:ORANGE_TEST_PG_BIN = (Resolve-Path target/postgres-tests/pgsql/bin).Path
$env:ORANGE_TEST_TRANSFER_TOOLS = (Resolve-Path target/interop/tools/ffmpeg/ffmpeg-9.0.2-essentials_build/bin).Path
$env:ORANGE_TEST_TEAM_SERVER = (Resolve-Path target/portable-0.2.181-node-maintenance/orange-team-server.exe).Path
$build = cargo test --workspace --locked --bin orange-streaming --no-run --message-format=json
if ($LASTEXITCODE) { throw 'Desktop test build failed' }
$desk = @($build | ForEach-Object { $_ | ConvertFrom-Json } | Where-Object { $_.target.name -eq 'orange-streaming' -and $_.profile.test -and $_.executable })
if ($desk.Count -ne 1) { throw 'Expected one desktop test binary' }
$env:ORANGE_TEST_MAINTENANCE_DESK = $desk[0].executable
cargo test --workspace --locked --test tenancy -- postgres_node_maintenance_impact_is_scoped_and_read_only --ignored --test-threads=1 --nocapture
```

For a local build, run `cargo xtask package-portable` in a fresh target directory and point the test at that package. The matching unit test enumerates all 512 three-show, three-node eligibility graphs. Synthetic database cases cover role checks, concurrent demotion, team boundaries, shared slots, stale policy, bounded results and read-only behaviour. The transfer exercise checks the advice against real local claims before and during a handoff.
