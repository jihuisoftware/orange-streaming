# Review alerts for one show

Orange Streaming 0.2.166 adds a read-only timeline for a scheduled team broadcast. Use it to find which node and output were involved, how long the service observed a problem, and whether anyone acknowledged it. The current preview uses [schema 27](team-alerts.md#deployment). The timeline distinguishes audio and video delivery incidents even when the same destination loses both. Update the desktop and team HTTP service together. A reverse proxy must forward the authorization header and stream responses for `POST /v1/team/alerts.csv` with caching disabled.

## Inspect an incident

1. Choose **复盘本场** in the [alert inbox](team-alerts.md#handle-an-alert) to jump to an occurrence. From a schedule, **告警复盘** starts at the first recorded incident. Either route keeps the current room and live controls selected. All active team members, including viewers, can read the report.
2. Check the room, schedule and snapshot time. All times are UTC. An overdue sampler warning means the service lacks a recent sweep. An empty snapshot can mean the show finished before alert monitoring was introduced, or the service missed an event.
3. The timeline divides the window into 64 intervals. A dot marks one or more new alerts. Bar height shows the fraction of the interval with at least one alert. Hover for times and counts. Click a populated interval to select the first incident affecting it. A highlighted line marks the selected incident. The list shows 32 records per page. **最新告警** selects the last observation.
4. Inspect the generation, node, outcome, confirmation time and member number. Acknowledgement can come after the event has closed. An alert closed by a takeover or the end of a show does not establish that the original output recovered.
5. Select **导出本场告警 CSV** to save the displayed snapshot under a new filename. **刷新快照** requests a new reading. The service may have observed more changes since the window opened. Keep saved files within the team because they contain numeric member and infrastructure identifiers.

## Read the numbers

The chart starts at the scheduled start. Its right edge is the earlier of the scheduled end and snapshot time, extended to include the last observed event if necessary. It has a minimum width of one millisecond. Open alerts run to snapshot time. Terminal failure events appear as dots with zero duration. A missing or stale reading cannot prove uninterrupted service.

For example, one alert from 10 to 20 seconds and another from 15 to 22 seconds cover 12 seconds together. The two durations add to 17 seconds. The desktop shows 12 seconds. The offline summary reports both `union_ms = 12000` and `sum_ms = 17000`. These describe service observations. Use independent receiver evidence for viewer outages and the usage ledger for billing.

| Field | Meaning |
| --- | --- |
| `as_of_ms`, `checked_ms`, `watched` | Database snapshot clock, most recent complete sampler pass if any, and whether the show is on the watch list. A recent sweep describes service health only. |
| `generation`, `node`, `slot` | Run number, optional numeric node ID and one-based output position. A missing run or ambiguous lane order leaves the corresponding field blank. |
| `observed_ms`, `resolution` | Elapsed time since detection up to closure or the snapshot. A closure records `recovered`, `replaced` or `ended`. A blank outcome indicates an open alert. |
| `ack_ms`, `acknowledged_by`, `response_ms` | First acknowledgement, numeric member ID and delay since opening. All three are blank until acknowledgement. |
| `minutes`, `retries`, `skipped`, `lost_packets` | Stored minute rows, retry count, skipped frames and packets lost to queue overflow for that generation and output across the show. These values repeat on matching incidents. Count them once per generation and slot. Blank fields indicate no reliable match. |
| `affected_lanes`, `unmatched` | The JSON summary counts distinct matched generation and slot pairs and delivery or video alerts without a match. |

## Export and verify

The [endpoint](../apps/team-server/src/alerts/export.rs) accepts a JSON object such as `{"show":123}` with the usual team bearer authentication. The service derives the team from active membership. A foreign show returns the same response as an absent show. The [query](../apps/team-server/src/alerts/export.sql) reads one database snapshot. It omits titles, viewer text, member names, node labels, route names, raw destination IDs, addresses, keys and media.

The file uses UTF-8, a fixed header and format version 1. Rows are ordered by opening millisecond and then alert ID. Each row carries the same scope, total count and a successive one-based position. An empty report has one scope row with zero alerts, position zero and no incident fields.

Run this from the team binary directory, substituting the saved filename.

```powershell
.\orange-team-server.exe verify-alerts .\orange-alerts-123.csv
if ($LASTEXITCODE) { throw 'Invalid incident snapshot' }
```

The [validator](../crates/program/src/team/alerts/review.rs) runs locally without a database or account. It reads one line at a time, checks scope, row count, ordering, uniqueness, intervals, outcome, acknowledgement and repeated counters, and prints a JSON summary. A malformed or truncated file fails. Consistency checks cannot prove file origin or detect every deliberate edit. Retain the original export.

## Reproduce

Run the [Windows integration procedure](team-alerts.md#reproduce-on-windows) with the 0.2.164 service as the schema 24 fixture. The receiver test checks an open alert, a recovery and a second incident closed by stopping the show. It also checks the read-only role, cross-team isolation, revocation, saving without overwrite, and offline verification. Synthetic rows exercise overlaps and seeking through several pages of the same show. The [desktop tests](../apps/desktop/src/team/alerts/review/tests.rs) drive the timeline with pointer input. See the [development log](progress.md) for the environment and outstanding checks.
