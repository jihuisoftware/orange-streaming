# Check the impact of maintaining a team node

Use this read-only check before draining a logical node. The 0.2.192 preview uses the matching desktop and team service on [database schema 28](team-upgrades.md). It never changes maintenance policy, moves an output or makes a reservation.

## Operator procedure

1. Sign in as a team administrator. Open a room and refresh **查看或刷新开停播排期**. Expand **播出节点与维护** and click **检查维护影响** next to the node you plan to service.
2. Verify the node, team policy and time. The report includes all rooms in your team with routes on that node. Other teams sharing the machine need their own checks. An empty result does not establish that the entire machine can be shut down.
3. Review sending shows first. The report tries to give each sending show a different spare node. Investigate shared candidates, missing voice or capture capability, stale leases, unsupported supervisors and transfers already in flight. A listed show may need to finish on its original node.
4. [Compare overlapping shows](#compare-overlapping-shows) for the next 24 hours on the registered routes. Queued shows generally have no assigned host. Their alternatives reflect present availability. Review the [booking checks](booking-checks.md) separately for time conflicts and costs.
5. **刷新维护检查** requests a fresh snapshot. After 15 seconds the desk hides suggestions and overlap counts and restores the full list. **定位本场** opens that schedule in the current room. For another room, use the room number in the report. Changing room, losing administrator access or observing a new node policy revision discards the report.
6. When ready, separately drain the node for this team. A drain prevents new claims and leaves active publishers running. For each approved move, [check and confirm the transfer](node-transfers.md), then verify the replacement and every destination. A planned move interrupts all outputs of that show.

## Compare overlapping shows

An available backup for each show does not guarantee that all shows can use a different node at the same time. The desk shows peak simultaneous demand and how many intervals have a shortfall. Each start or end can split a period into two intervals. An ending show releases its node exactly at its end time.

1. Select **最大缺口** to find the earliest interval with the largest shortfall. Use **上一时段** and **下一时段** to examine the other intervals in order. Times include the local UTC offset.
2. Select **只看相关场次**. The list keeps shows with no candidate, shows competing for a common set of nodes and any live suggestion occupying one of those nodes. Other shows may run at the same time without contributing to this conflict. **定位本场** still opens only the selected room's schedule.
3. Check the number of shows with no candidate first. Restore the missing capability or add a suitable worker. For a shared candidate, consider [rescheduling](rescheduling.md) one of the queued shows, changing the maintenance window or arranging another independent node.
4. The first count assumes every proposed live transfer goes ahead and holds its suggested node until the scheduled end. If reconsidering those suggestions could reduce the shortfall, the desk also shows the smallest possible shortage in that interval. Review alternative destinations before moving any show.

For example, live show A can move to B or C and is currently assigned B in the preview. Two later shows can use only B. With one of them running, the initial plan is short one node. Moving A to C instead would cover that interval. When both later shows overlap, the initial plan is short two and even the best reassignment is short one. A fourth show with its own independent node does not belong in the filtered list.

The [service](../apps/team-server/src/schedule/maintenance/coverage.rs) reuses the current worker snapshot. It considers eligible live shows, queued starts and recoveries. Other active states are counted separately for manual review. The estimate clips windows at the current time and the 24-hour boundary. If either page is incomplete, the desk withholds the overlap analysis. A compatible older service can still return the original individual checks.

Each interval is evaluated independently. A node that works throughout one interval may be needed elsewhere in the next. Compare the [whole-show plan](#keep-one-node-throughout-a-show) before arranging transfers.

An [accepted live handoff](node-transfers.md#capacity-during-a-handoff) can use the last slot on a candidate host. Refresh this report after a move. A suggestion alone never reserves a slot.

## Keep one node throughout a show

Select **查看整场分配** on a fresh, complete report. A suggestion keeps the same alternate logical node from the start of the checked interval until the end of the show or the 24-hour boundary, whichever comes first. A live show starts at the snapshot time. Two shows may use the same node if the first ends at or before the second starts. These checks use current eligibility and never reserve, transfer, start or stop a show.

Consider three shows. The first needs node B until 10:30. The last needs C from 10:30. A third runs from 10:15 to 10:45 and could use either node. Each half has enough capacity. The middle show would have to move from C to B halfway through. The whole-show report groups the three shows as a conflict. Moving the last start to 10:45 would let the middle show stay on C. Refresh after any calendar edit.

- **整场建议** identifies a complete arrangement for that group. The service first tries to preserve current live suggestions. If that search cannot produce a plan within its budget, it can reconsider them. **只看在播差异** compares revised choices with the original live plan. A different suggestion is one option. It does not prove that every alternative requires that particular change.
- **冲突与未算定** filters the report. A numbered conflict means the whole group cannot be assigned under these constraints. Members are linked by overlapping time and a common candidate, directly or through another show. The group can include shows that could individually be placed. A group with no solution receives no partial allocation. Independent groups can still have complete suggestions.
- **未算定** means the bounded search did not establish feasibility. Review the affected shows manually. Excluded shows remain separate. A complete result never guarantees future capacity, readiness on physical machines or continuous playback through a transfer.

The [planner](../apps/team-server/src/schedule/maintenance/coverage/continuity.rs) reuses the same frozen requirements and eligible workers as interval analysis. It considers the most constrained remaining show first. Each group gets up to 64 tentative placements per show in each of the fixed and flexible searches. The alternatives per show are bounded by the number of rows, since all other rows together can occupy at most one fewer distinct nodes. An exhausted search discards tentative placements. Old services can omit the new section. A partial report, an expired snapshot or a changed node policy cannot expose a whole-show plan.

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
$env:ORANGE_TEST_TEAM_SERVER = (Resolve-Path target/portable-0.2.192/orange-team-server.exe).Path
$build = cargo test --workspace --locked --bin orange-streaming --no-run --message-format=json
if ($LASTEXITCODE) { throw 'Desktop test build failed' }
$desk = @($build | ForEach-Object { $_ | ConvertFrom-Json } | Where-Object { $_.target.name -eq 'orange-streaming' -and $_.profile.test -and $_.executable })
if ($desk.Count -ne 1) { throw 'Expected one desktop test binary' }
$env:ORANGE_TEST_MAINTENANCE_DESK = $desk[0].executable
cargo test --workspace --locked --test tenancy -- postgres_node_maintenance_impact_is_scoped_and_read_only --ignored --test-threads=1 --nocapture
```

For a local build, run `cargo xtask package-portable` in a fresh target directory and point the test at that package. The live matching test enumerates 512 three-show, three-node graphs. A second test enumerates all 4,096 four-show, three-node graphs across five time windows and compares both counts with independent exhaustive search. The whole-show test enumerates a further 4,096 graphs against an independent assignment search. Run `cargo test --locked -p orange-team-server -- maintenance_` for the focused checks. The PostgreSQL trial checks an interval-by-interval success that requires a mid-show switch, then moves one queued booking and checks that four shows have continuous placements. It compares database state before and after each read. To measure the largest complete report in the synthetic fixture, run `cargo test --locked --profile packaging -p orange-team-server -- maintenance_overlap_bounded_dense_snapshot --ignored --nocapture`. Synthetic database cases cover role checks, concurrent demotion, team boundaries, shared slots, stale policy, bounded results and read-only behaviour. The transfer exercise checks the advice against real local claims before and during a handoff.
