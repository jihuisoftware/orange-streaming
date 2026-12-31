# Check and upgrade a team database

The Windows 0.2.192 beta uses **schema 28** for [handoff capacity](node-transfers.md#capacity-during-a-handoff). The first 0.2.192 preview used schema 27. Compare the reported schema even when the application versions match. Back up the database and route files and stop all team publishers and services before upgrading.

Orange Streaming 0.2.189 through 0.2.191 use PostgreSQL schema 27. The [alert migration](../apps/team-server/src/audio_alerts.sql) retains existing incidents and extends the permitted kinds and destination constraint. The original 0.2.178 packages and development previews did not all use the same schema. Check the binary and the database separately before connecting a service or playout worker. Local Windows rooms and the independent studio do not use this database.

[Check the extracted Windows node](node-package.md) against a separate trusted build before setting up database access.

## Inspect without applying migrations

Use a dedicated terminal on a trusted host. Supply the connection through the existing deployment environment variable `ORANGE_DATABASE_URL`. Keep the connection string out of command history and reports.

```powershell
.\orange-team-server.exe --version
.\orange-team-server.exe check-database
```

The first command works offline. It reports the application version and the database schema supported by the binary. Compare those values with `version` and `database_schema` in the node ZIP's `manifest.json` or the desktop's `portable.json`. The Windows packager checks the actual service binary before producing each package.

The second command uses a read-only, repeatable-read transaction. It prints one JSON report containing the installed and required versions, pending migration count and activity counts. It does not start a worker, initialize an empty database or print names, routes, stream keys, user records or the connection string.

| Status | Meaning and action |
| --- | --- |
| `current` | The migration history and checked schema markers match. Start with `--require-current` to keep migration separate from deployment. |
| `empty` | The current schema has no recognized team database or other relations. Verify the target before initializing it. |
| `upgrade_required` | Check the source version and arrange a maintenance window. |
| `newer` | Use matching or newer software. Never edit the recorded versions to force a downgrade. |
| `invalid_history` | The version list has a gap or duplicate, is empty, or a required marker is missing. Inspect a backup before proceeding. |
| `unrecognized` | Other relations exist in the target schema without the team migration history. Check the database and search path. |

An ordinary check succeeds for `empty`, `upgrade_required` and `current`. The strict check below succeeds only for `current`. Incompatible states return a nonzero exit code. A connection or query error may produce no report. The check does not audit all stored data or verify backup restorability.

```powershell
.\orange-team-server.exe --require-current check-database
if ($LASTEXITCODE -ne 0) { throw 'Team schema is not current' }
```

## Apply a planned upgrade

1. Stop new bookings, allow broadcasts to finish and stop all old services and playout workers. Back up PostgreSQL and route files. Verify the backup on a separate database before the maintenance window.
2. Review `activity`. Active shows include starting, sending and stopping. `due_now` counts queued shows within their start and end times. `starts_within_15_minutes` gives advance warning. `recent_workers` counts route registrations with a heartbeat in the last 15 seconds. Zero counts cannot prove all services have stopped.
3. Run the maintenance command using the exact `installed_schema` reported by the inspection. Use 0 only for an intentionally empty, dedicated database. The example below is for schema 27.
4. Run the strict check again. Verify room access, future bookings and node registrations with matching binaries. To roll back, stop all new processes and restore the pre-upgrade database and corresponding builds together.

```powershell
.\orange-team-server.exe migrate-database --from 27
if ($LASTEXITCODE -ne 0) { throw 'Check the target and maintenance window' }
.\orange-team-server.exe --require-current check-database
if ($LASTEXITCODE -ne 0) { throw 'Check the upgraded database' }
```

The [maintenance path](../apps/team-server/src/store/database.rs) acquires the startup migration lock and rechecks the baseline. For existing schedule tables it also requests short-lived table locks before pending changes. Active shows, due bookings, recent workers or lock contention block the explicit migration. A future start inside the warning window is advisory. Migration statements and the version updates share a transaction. If the response is lost, inspect the database again before retrying.

## Start without implicit migration

Apply the prefix to each command separately. Use the two examples in separate processes.

```powershell
.\orange-team-server.exe --require-current serve
.\orange-team-server.exe --require-current playout 'C:\OrangeConfig\route.json'
```

The prefix also works with `create-team` and `youtube-chat`. It prevents automatic schema changes. Normal operations still need their usual database write access. Without the prefix the existing startup path can still apply pending migrations. Invalid command forms, invalid listener addresses, unreadable route profiles and malformed chat identifiers fail before that path runs.

## Local regression

Use a fresh temporary PostgreSQL cluster and the previous schema 25 and 27 builds. The [test](../apps/team-server/tests/tenancy/database.rs) starts its own service processes. It checks an empty database, a read-only login, active and upcoming slots, stale baseline refusal, a deliberate DDL failure, concurrent migration attempts and the preservation of bookings. It also tests newer and damaged version histories, rollback on a failure in migration 28 and refusal of a disabled capacity guard. A separate upgrade test runs the single migration from schema 27.

```powershell
$env:ORANGE_TEST_PG_BIN = (Resolve-Path target/postgres-tests/pgsql/bin).Path
$env:ORANGE_TEST_PRIOR_SERIES = (Resolve-Path target/portable-0.2.178/orange-team-server.exe).Path
$env:ORANGE_TEST_PRIOR_CAPACITY = (Resolve-Path target/portable-0.2.191/orange-team-server.exe).Path
$env:ORANGE_TEST_TEAM_SERVER = (Resolve-Path target/portable-0.2.192/orange-team-server.exe).Path
cargo test --workspace --locked --test tenancy -- postgres_database_preflight_and_controlled_upgrade postgres_capacity_upgrade_from_schema_27 --ignored --test-threads=1 --nocapture
```
