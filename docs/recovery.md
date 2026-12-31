# Playback after recovery

Orange Streaming 0.2.111 adds per-output checks for team shows after a [planned transfer](node-transfers.md), a supervisor restart or a lost lease. The new run starts with **every intended target unconfirmed**, including targets that never connect. The first generation and earlier installations without target records keep their existing history.

## During a show

A failed destination can [retry immediately](team-retry.md) from the team console. Confirm progress on the new connection before collecting playback evidence.

1. Open the team console and find the replacement generation under **接管核验**. Check the destination and canvas for each line.
2. Watch on an independent receiver or the actual platform player. Look for content unique to this generation. If the old stream could still be buffered and you cannot tell which picture is playing, leave the recognition box clear.
3. Select **记录实际观看结果** for that destination and choose the receiver, picture and sound separately. A silent protective scene can have a picture and no sound. An optional screenshot or recording stays on the operator's computer. Only its SHA-256 is submitted.
4. If the observed picture matches the new run, check **我在观看端辨认出本代接管后的…** and save. Otherwise save an ordinary observation. A switch, connection change or stale video report may require refreshing and checking again.

For **听到声音**, the service also checks recent audio writes on the same connection when the worker provides track clocks. A receiver might still play buffered sound after an interruption. If the checkbox disappears, keep your actual answers, save an ordinary observation, refresh and listen again. Never select **没有声音** just to get a confirmation. On older nodes the desk warns that only the video clock is available.

Check both orientations before returning to the main scene. To restart presenter speech, [choose a segment](team-programme.md) after the return. Confirmations do not switch scenes, stop a worker or grant it a lease. They record what the operator identified. The system cannot authenticate what a person saw.

## Reading a run

The console and the latest 100 runs use the same [summary](../apps/team-server/src/viewing/summaries.sql). Each destination keeps the first explicit recognition for each receiver type. Later reports can still describe a new outage. An empty confirmation means no qualifying observation has been recorded.

| Field | Meaning |
| --- | --- |
| `origin` | Previous planned release, confirmed lease expiry, or previous supervisor stop. Missing timestamps leave the duration unknown. |
| `video_reported`, `first_video_report_ms` | The service received a worker status reporting a completed video write on this output. Audio or a connection alone is insufficient. |
| `controlled` | First explicit recognition on a controlled receiver. |
| `platform` | First explicit recognition on the platform player. Literal loopback destinations and localhost cannot receive this mark. |
| `elapsed_ms` | Time from the origin to the database recording the observation. Includes human reaction and reporting time. |
| `sequence`, `connection`, `at_utc` | Reference to the observation, sending connection and service time. |
| `recognized`, `sound` | Identified picture and scene revision where applicable, plus the independent audio result. |

All elapsed values use the same database clock. Missing or reversed intervals return null. A receiver can decode a frame before the next status reaches the service. Never subtract these durations to estimate transport latency. There is no automatic platform pass or recovery deadline verdict.

## Service contract

Back up the database and private route configuration. Update the service, supervisors, workers and desktop together. [Schema 25](team-alerts.md) adds team alerts. [Schema 24](team-withdrawals.md) adds answer stop receipts. [Schema 23](team-answer-history.md) adds answer history by generation. [Schema 22](team-replies.md) adds operator-written replies. [Schema 21](comment-shortlists.md) adds shared comment ordering. [Schema 20](../apps/team-server/src/recovery.sql) stores the output identifier, orientation and loopback flag when a replacement claims the show. It does not duplicate publish addresses or keys. A rollback requires the earlier matching backup and binaries.

For `console`, find a target in `recovery.targets`. Its optional `offer` contains the current connection and expected picture. To submit an explicit recognition as an administrator or operator, copy `offer.expected` to the top-level `recognition` field on `viewer_check`. Use the current show, generation, destination and connection. Omit `recognition` for the original observation workflow.

```json
{
  "operation": "viewer_check",
  "id": 42,
  "generation": 2,
  "recognition": { "picture": "backup", "revision": 0 },
  "check": {
    "request_id": "8a2e342fa7804565aa6aba1aaa22e112",
    "destination": "portrait",
    "connection": 3,
    "receiver": "controlled_receiver",
    "picture": true,
    "sound": false
  }
}
```

An offer with `audio_recent: true` permits a positive sound result. With `false`, only a picture observed without sound can be explicitly recognized. The service adds time since the last changed report to each packet age. Both limits are inclusive at 3,000 ms. A missing, malformed or impossible audio age in a track report fails the sound check. Only a legacy report with no `tracks` field omits `audio_recent` and retains the earlier video-only check. Ordinary observations remain available in all three cases while the connection is sending.

Use a fresh request ID per observation. An identical retry returns the current console without duplicating the record. A changed payload for the same ID conflicts. A negative picture cannot be marked. The server rechecks the active generation, lease, receiver type, connection, scene revision, pending switches and the three-second video progress window under the schedule lock. A fixed safety picture or full-screen presenter has no switch revision. A new picture cannot be assumed from the preview or from an earlier connection. A committed first recognition remains part of the run after a reconnect.

## Reproduce the local checks

Use the [transfer fixture](node-transfers.md#local-verification) and enable the scene exercise to include forced supervisor loss. Keep the database disposable. Run `cargo test --locked --workspace` for the protocol and desktop interaction tests.

- [Receiver probes](../apps/team-server/tests/tenancy/recovery.rs) start one local FFmpeg process per canvas. Each records the original streams and writes decoded RGB frames to a pipe. The test timestamps the first complete frame on each pipe using the harness monotonic clock, checks the protective colour and continues draining the pipe.
- `request_to_decoded_ms` starts immediately before the transfer request. `fallback_request_to_decoded_ms` also includes the simulated receiver failure and its priority window. `owner_exit_to_decoded_ms` starts just before stopping the owner process and includes lease expiry. Arrays list landscape then portrait.
- The fixture submits controlled observations programmatically. `release_to_report`, `fallback_release_to_report` and `lease_expiry_to_report` use the database clock. Their `confirmed_ms` includes the time taken to run validation checks. These values cannot measure a human response.
- The [database fixture](../apps/team-server/tests/tenancy/recovery_guard.rs) injects synthetic statuses for a remote-labelled output, stale video, missing and delayed audio, a legacy worker and a disconnected second output. It never accesses a platform.

Independent physical machines, actual platform players, sustained streaming and WAN faults still require separate acceptance.
