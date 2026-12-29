# Daily and weekly team bookings

Operators and administrators can schedule 2–31 shows together from a saved room in the team workspace. The limit includes the first show. Each show gets an independent ID, output lease, reservation and run history. The desktop can close after the service accepts the batch.

## Schedule the shows

1. Save the room. Open **查看或刷新开停播排期**, pick a route and leave **立即开播** off. Enter the first local start time and the duration in minutes. Select the [model preference](model-dispatch.md) only if the presenter needs it.
2. Turn on **重复排期**. Select **每天** or **每周** and set the count including the first show. Check the local date, time and UTC offset for every occurrence. For example, a weekly series of three beginning Wednesday at 19:00 starts on that Wednesday and the next two Wednesdays at 19:00.
3. Click **检查全部场次**. Review each slot's existing peak concurrency, room and destination conflicts, and projected spending. Expand **首场与执行端详情** for the shared content and current worker inventory. A missing worker or incomplete package needs attention even when the calendar is clear.
4. Select **确认提交全部 … 场**. The service checks the saved revision, locks the destinations and checks each reservation again. A conflict or a hard budget denial anywhere rolls back the whole batch. If the response is lost, keep the same settings and choose **重试原批次**. This may create the shows if the first attempt never committed.
5. Check the returned show IDs in **最近提交的重复排期**. Use the regular calendar controls to cancel or stop an individual show. An identical retry never reactivates a cancelled show. The default calendar displays up to 200 entries. [Browse by ID or reopen a whole series](rescheduling.md) to reach older bookings. The latest receipt stays in the current desk until it is replaced, the room changes or the desk closes. After reopening, refresh the calendar before submitting again.

## Time, costs and retries

The [desktop](../apps/desktop/src/team/calendar/repeat.rs) adds calendar days in the workstation's local time zone. Each proposed start must resolve to exactly one instant. Nonexistent and ambiguous times require a new choice. Duration is elapsed time. Across a clock change, a 24-hour duration can overlap the next day's start. Equal end and start times are allowed. All starts must be in the next 366 days. Later changes to the workstation's time zone do not move accepted shows.

The [service](../apps/team-server/src/schedule/series.rs) receives explicit instants in seconds. The first and later occurrences share the same frozen room revision, route, duration and optional model preference. Each charge estimate uses the same per-show rounding and model allowance as a [single booking](booking-checks.md). The displayed commitment includes prior occurrences in the same UTC start month. A month boundary starts a separate calculation. A warning-only policy can accept a batch over budget.

The [protocol](../crates/program/src/team/series.rs) adds two operator actions. The inspection action `check_series` does not reserve anything. The submission action `book_series` takes a 32-hex-digit request ID. The service scopes it to the team and creator and assigns one unique ordinal key per show. Reusing that ID with a different count, start, duration, route, room revision or preferred model fails. A matching retry after a service restart returns the original IDs, even if the current draft has changed. The retry button is local to the unchanged desktop request. A replayed receipt returns IDs without recalculating past budget reminders.

Deploy the matching team service, desktop and nodes together. Version 0.2.180 uses schema 26 for [rescheduling](rescheduling.md). [Check the database](team-upgrades.md) before deployment. To change the start time of one unclaimed occurrence, edit it in place. The remaining dates retain their original times. There is no background rule that creates additional shows.

## Local checks

Use a disposable test profile with PostgreSQL tools, FFmpeg, the matching portable build and a local Mandarin voice. The tests launch isolated PostgreSQL clusters, local service processes and loopback receivers. No platform credentials or production database are needed.

```powershell
cargo test --locked --workspace -- team::series:: team::calendar::
$bundle = (Resolve-Path target/portable-0.2.182).Path
$env:ORANGE_TEST_TEAM_SERVER = Join-Path $bundle 'orange-team-server.exe'
$env:ORANGE_TEST_PG_BIN = (Resolve-Path target/postgres-tests/pgsql/bin).Path
$env:ORANGE_TEST_SERIES_TOOLS = (Resolve-Path target/interop/tools/ffmpeg/ffmpeg-9.0.2-essentials_build/bin).Path
cargo test --locked --workspace --test tenancy -- postgres_repeated_bookings_are_atomic_and_idempotent postgres_series_starts_and_ends_only_the_uncancelled_occurrences --ignored --test-threads=1 --nocapture
```

The [database test](../apps/team-server/tests/tenancy/series.rs) crosses a UTC month boundary and checks budget rollback, late destination conflicts, concurrent retries, revisions, service restart, role isolation and the 31-show limit. The [playout test](../apps/team-server/tests/tenancy/series_playout.rs) uses three ten-second slots instead of waiting several days. It cancels the middle one, updates the room, moves the last start by four seconds and restarts the service. Two node processes on the same machine compete for the remaining shows. FFmpeg and FFprobe check the recorded receiver files for both orientations and the original spoken opening. This does not establish physical node failover, real platform delivery or long-run stability.
