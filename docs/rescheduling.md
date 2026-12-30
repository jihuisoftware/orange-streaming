# Find and reschedule a team broadcast

**Version 0.2.180 requires team schema 26.** Use the [read-only check and controlled upgrade procedure](team-upgrades.md) to avoid migrating on first startup. Back up PostgreSQL and route files before deploying. Stop worker processes during the upgrade and deploy the matching desktop, service and nodes together. Check `database_schema` in the node manifest even if the package version matches an older preview. Older team binaries refuse the upgraded database. Rollback requires the pre-upgrade backup and matching older binaries. Independent local broadcasts do not use this database.

## Find a show after reopening a room

Open **团队工作台**, select a room and choose **查看或刷新开停播排期**. All members of that team can browse the room.

- **按编号浏览** lists up to 50 shows per page, starting with the newest ID. **更早 50 场** continues below the last displayed ID. Inserting a new show or changing a start time does not shift the page boundary.
- Enter a positive ID and select **查找场次**. Only a match in the current room is returned.
- **查看同批次** on any [daily or weekly occurrence](booking-series.md) retrieves the original batch in its original order. The list includes cancelled and rescheduled entries. The service groups shows by team, room, creator and original submission. The client receives the occurrence number and never needs the original request key.
- **返回常用排期** restores the default view, which prioritizes upcoming and active shows and displays up to 200 entries.

## Verify an upcoming occurrence

Choose [复查待播场次](booking-checks.md#recheck-a-queued-show) on a queued row before its first worker claim. This reads the frozen programme and reports current worker availability. Rescheduling invalidates the old result even if the occurrence later returns to the same time.

## Change one start time

An operator or administrator can select **调整开播时间…** on a future booking with no prior execution attempts. Enter a new start in local time. Review the show ID, start, end and offsets, then click **确认本场改期**. Choose **放弃改期** to leave the schedule unchanged. A missing or ambiguous local time requires a different choice.

The service uses its own clock. Both the original and proposed starts must still be in the future, and the new start must be within 366 days. The show retains its ID, duration, saved room revision, media, route, model preference and original unit prices. Check worker availability and capture grants for the new time. A change of duration, content or route needs a new booking.

The [service](../apps/team-server/src/schedule/retime.rs) serializes a change with the first worker claim. It checks room overlap, destination use and team concurrency while excluding the show being moved. Moving across a UTC month also checks the receiving month's current budget using the frozen rates. A conflict or hard budget denial leaves the original slot and alert time intact. Legacy bookings without a price snapshot cannot be moved.

The [migration](../apps/team-server/src/schedule_time.sql) initializes a separate time revision at zero. Successful moves increment it and record the old and new start in the audit log. An immediate retry with the same revision and target can return the existing result. If the response is lost, refresh and inspect the ID. An older form cannot overwrite an intervening change even if the time has since returned to its original value. The updated desk binds a queued cancellation to the displayed time revision. It cannot stop a live show with that request.

## Local checks

Use the matching portable folder and separate, disposable PostgreSQL clusters. Set the previous series build only for a schema 25 upgrade test. No production database, microphone or platform credentials are needed.

```powershell
cargo test --locked --workspace -- team::calendar:: team::series::
$env:ORANGE_TEST_TEAM_SERVER = (Resolve-Path target/portable-0.2.182/orange-team-server.exe).Path
$env:ORANGE_TEST_PRIOR_SERIES = (Resolve-Path target/portable-0.2.178-series/orange-team-server.exe).Path
$env:ORANGE_TEST_PG_BIN = (Resolve-Path target/postgres-tests/pgsql/bin).Path
$env:ORANGE_TEST_SERIES_TOOLS = (Resolve-Path target/interop/tools/ffmpeg/ffmpeg-9.0.2-essentials_build/bin).Path
cargo test --locked --workspace --test tenancy -- postgres_repeated_bookings_are_atomic_and_idempotent postgres_series_starts_and_ends_only_the_uncancelled_occurrences --ignored --test-threads=1 --nocapture
```

The [transaction test](../apps/team-server/tests/tenancy/series.rs) exercises clock revisions, concurrent editors, a cross-month rollback, a 240-show calendar and a batch created before restart. The [playout test](../apps/team-server/tests/tenancy/series_playout.rs) uses two workers on one Windows host and local landscape and portrait receivers. It cancels the second slot, moves the third, restarts the service and checks that late requests cannot disrupt a live show. The test uses short windows and a local Mandarin voice. Physical failover and platform playback remain separate checks.
