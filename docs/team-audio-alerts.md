# Team audio delivery alerts

An active publisher can keep sending video while its audio packets stop. Orange Streaming 0.2.189 adds a per-destination **目标音频发送进度未更新** incident for scheduled team shows. This check uses transport evidence. Silent samples still produce audio packets. Use an independent player to verify sound and picture.

## Before starting a team service

The current preview requires PostgreSQL schema 28. Audio alerts were introduced in schema 27. Read the [upgrade procedure](team-upgrades.md) and back up the database and route files during an off-air maintenance window. Deploy matching service, node and desktop builds together. Starting the ordinary service can migrate the database automatically. Use `--require-current` when the database must remain unchanged. Do not start an earlier binary against an upgraded database. Roll back with the corresponding database backup and binaries. Personal Windows rooms and the independent studio do not use this schema.

The [migration](../apps/team-server/src/audio_alerts.sql) changes the two checks on alert kind and destination in a transaction. It preserves the alert IDs, the acknowledgement history and the existing unique index on open occurrences. If the existing checks cannot be identified uniquely, the upgrade stops.

## Operator workflow

1. In **团队多房间监看**, compare the connection count to the number of unresolved audio and video alerts for the current generation. One destination can have both issues. Acknowledging an issue leaves it in the unresolved count.
2. Open **团队直播中控** and check the target's most recent packet ages. These are the worker's readings when it reported the connection. A very old or unavailable reading is omitted. Match the generation and destination before investigating the encoder and receiver.
3. Open **团队告警** and acknowledge the specific incident. Only an operator or administrator can acknowledge it. Check the actual player before deciding to reconnect a destination. Acknowledgement does not change the publisher, reset monitoring or alter billing.
4. Review the incident timeline or download the [CSV](alert-review.md). The new kind is `no_audio`. A matching quality history supplies a numeric lane. A missing lane stays unassigned. Overlapping audio and video intervals count once in total affected time.

## Detection and recovery

The [worker](../apps/media-worker/src/meter.rs) reports elapsed connection time and separate audio and video packet ages. The [sampler](../apps/team-server/src/alerts/scan.sql) uses the latest report for the live schedule and generation, up to ten seconds old. It observes the reported ages without adding the time since the report arrived. The HTTP service needs to be running.

- If the audio age exceeds 3,000 ms, open an incident for that destination. A reported null audio age means no audio yet. Allow the first 3,000 ms of that connection.
- A healthy video clock alone cannot clear an audio incident. A new sending observation for that destination with audio age from zero through 3,000 ms can clear it. Subsequent loss creates a new occurrence.
- Missing or malformed audio evidence, a stale status, a disabled output or a retry cannot establish recovery. Earlier workers without the new clock object provide no audio verdict. Existing video rules continue independently.
- A replacement generation ends the old incident as replaced. A terminal show ends it as ended. Brief faults between samples may be missed. No audio samples, credentials or viewer data are added to the report.

## Local regression

Use the [PostgreSQL preflight tests](team-upgrades.md) and [team alert tests](team-alerts.md#reproduce-on-windows). The first starts from schema 25. The second can start from the 0.2.188 schema 26 service. Both operate on temporary loopback clusters. The live worker sends two generated outputs. A separate [synthetic report test](../apps/team-server/tests/tenancy/alerts/audio.rs) checks an independent video recovery, the first-packet grace period, malformed, old and stale readings, the team wall, acknowledgement permissions and redacted exports. It does not require a platform account.
