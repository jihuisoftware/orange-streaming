# Compare monthly usage by room

The Windows room usage preview adds a per-room comparison to **团队工作台 → 用量与账单**. Use the matching preview desktop and team server. The comparison uses existing billing lines and has no new migration, price or admission rule. The node archive now reports database schema 25 in its manifest. The original 0.2.178 node archive listed 14 even though the service used 25.

## Find an outlier

1. Enter the UTC month in which the shows started. Select **全部房间**, click **读取用量** and expand **按房间对比**. A room appears if it has a schedule for that month, including cancelled or unstarted schedules.
2. Sort by **含预留费用** to see which rooms account for the largest share of recorded costs and outstanding reservations. **节目时长** ranks programme time and **重试次数** ranks output retries. Equal values are ordered by room ID. Each group contains at most 20 rooms.
3. Select **只看待核对** to see rooms with partial observations, unmetered shows or rejected checkpoints. Each row still includes the whole month for that room. Live coverage is displayed separately. A missing GPU reading remains unavailable, distinct from a measured zero.
4. Choose **查看 #… 场次** to read the room's first page of individual shows. Expand a show to review generations and destinations. **返回全部房间** restores the full scope and first page.
5. Use the existing CSV export for reconciliation. It covers the selected month and scope, independently of the comparison filter and either page position. Sum the numeric costs on show rows and count unmetered rows separately. Their cost cells are blank. A room with only unmetered history shows no amount in the comparison. Recorded costs exclude outstanding reservations. A download is a new snapshot, so compare stable periods or check for further playout activity.

## Service behavior

The [monthly query](../apps/team-server/src/billing/report.sql) starts with the authenticated team's billing lines for the requested UTC month. It groups after applying any room selection and before selecting the current 100-show page. Each show retains its frozen rates and rounding. Multiple execution generations contribute to one show. The service never sums an entire destination page into a programme duration.

The optional `comparison` request field has a zero-based `page`, an `order` of `committed`, `programme` or `retries`, and a boolean `review_only`. For a single-room scope omit this field. The original `after` cursor only controls the individual shows. A non-default comparison on a single room is rejected. A room from another team is unavailable.

The response adds `by_room` with the query, room count, flagged count, show count, reserved amount in fen and up to 20 room aggregates. The aggregate contains a numeric room ID. The desktop takes titles from its current authorized workspace. The query does not return programme text, member names or publishing addresses. An older response without the new field remains readable. A new client sends the original request shape for the default comparison.

The team totals, scope totals, room rows and show rows come from one SQL statement. Navigating to another group sends a new request. During active playout a room may move in the ranking between requests. The current team's policy and budget remain team-wide even when looking at a single room.

## Verification

Use a dedicated Windows PowerShell session and a local PostgreSQL tool directory. The integration test creates and shuts down its own temporary cluster. It uses generated rate and usage fixtures and sends no media to an external platform.

```powershell
cargo test --locked -p orange-streaming --bin orange-streaming -- team::billing::rooms::
$env:ORANGE_TEST_PG_BIN = (Resolve-Path target/postgres-tests/pgsql/bin).Path
$env:ORANGE_TEST_TEAM_SERVER = (Resolve-Path target/portable-0.2.178-room-usage/orange-team-server.exe).Path
cargo test --locked -p orange-team-server --test tenancy -- postgres_room_usage_totals_ignore_show_pagination_and_isolate_teams --ignored --test-threads=1 --nocapture
```

The [desktop tests](../apps/desktop/src/team/billing/rooms.rs) use pointer events and verify that comparison requests preserve the show cursor while drill-down resets it. The [PostgreSQL exercise](../apps/team-server/tests/tenancy/room_usage.rs) checks two teams, a read-only member, revocation, two execution generations, independent room and show pages, empty pages, reservations and per-room CSV sums. See [the development log](progress.md) for results and scope.
