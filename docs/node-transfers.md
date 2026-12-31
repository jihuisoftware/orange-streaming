# Moving a live team show to another node

Orange Streaming 0.2.110 lets an administrator request a planned transfer for one sending show. This is useful when a supervisor needs maintenance before the scheduled end. A move **disconnects and reconnects all outputs for that show**. Expect a gap at the receivers. Other shows keep their existing publishers.

Before taking a whole node out of service, [check its impact across team rooms](node-maintenance.md). Check the individual show again before confirming a move.

## Operator procedure

1. Check the spare node's route, installed components and authorization. The two supervisors must use different stable logical node IDs. For machine maintenance, drain new work on the original node first. Draining by itself leaves current shows running. A single transfer does not set or clear drain mode.
2. Open **团队工作台**, select the room and refresh **查看或刷新开停播排期**. Find the sending show and choose **检查可迁移节点**. This read-only check does not change the current publisher.
3. Review the source, execution generation and target choices. The service evaluates each process against the **frozen** show. A newer room draft cannot supply a different scene or voice. A candidate must be on the same route, idle, online, outside maintenance and have capacity. Its own registration must satisfy the scene protocol, capture grant, actor version and voice checks. A preferred model is informational during a transfer.
4. Choose **迁移到 …**. Verify the destination, show number and end time. Choose **确认迁移并重连输出** to submit. Before the owner starts releasing the show, **取消本次节点迁移** can withdraw the request. The server checks the phase again at cancellation. Once release starts, it is too late to cancel.
5. Watch the receipt in the calendar. The original worker continues sending until the new process acknowledges and the source rechecks eligibility. If the target cannot acknowledge within 15 seconds, the request expires without asking the original worker to shut down.
6. Confirm the actual replacement and check each destination. Scene programmes start on the frozen silent backup or the built-in pause screen. Inspect the preview, local equipment and output state before restoring the primary scene through **团队直播中控**. When the scene has media, [choose the level for the return](team-media-fades.md#standby-and-transfer). The replacement holds 100% of the booked gain. Select silence or a fade before confirming if that level would be too loud. Presenters omit the room opening and wait for an operator to [choose a rundown segment](team-programme.md). Pending questions and speech do not transfer.
7. In **查看执行记录**, check the source generation's requests and each successor's usage. The release-to-send time ends when the service first records a sending state from the next generation. Validate picture and sound separately at each viewer endpoint.

A move keeps the booking, its frozen assets and its scheduled end. Acknowledgement is a check of registration and current eligibility. It cannot prove a physical camera still works, a file will decode or a platform will accept the connection. If maintenance will affect other teams, coordinate their nodes and shows separately.

After a transfer, check both canvases using [the recovery panel](recovery.md). The transfer receipt itself only records the sender.

## What protects the live outputs

The [transfer service](../apps/team-server/src/schedule/transfer.rs) uses the normal team authorization and [worker eligibility checks](../apps/team-server/src/schedule/preflight.rs). Only an active administrator can request or cancel a move. The destination acknowledges from its ordinary claim loop. No output claim or new generation is created at this point.

The owner verifies the requesting member is still an administrator, the exact receiver still qualifies and the acknowledgement is less than three seconds old. A failed check aborts the move. Before stopping, the service also checks the target's last slot under a database lock. If another claim or transfer holds the lock, the target is draining or its slots are full, the request ends as `aborted` and the source keeps sending. Recheck capacity before retrying.

The owner then stops its media child and waits for exit. [Finalization](../apps/team-server/src/playout.rs) closes controls, settles usage, clears previews, releases the room and destinations and requeues the same booking in one transaction. If the owner dies or confirmation is lost, normal [publisher lease recovery](../apps/team-server/src/playout/leases.rs) still applies.

### Capacity during a handoff

From [team schema 28](../apps/team-server/src/transfer_capacity.sql), a waiting request or an acknowledgement alone uses no capacity. Once the owner accepts a move, other bookings on that host see one fewer free slot until the original lease expires or the owner releases the show. After release, the target slot and the team's seat stay available to the named receiver for that show for up to three seconds. A new generation, an abort or the scheduled end clears the hold. These checks use existing booking and transfer state. They create no output claims or billable time. A host with no configured slot limit still has no cap.

For three seconds after a confirmed release, the acknowledging process has priority. A [database guard](../apps/team-server/src/node_transfers.sql) rejects an earlier claim by a different process. After that window, normal recovery can use another eligible process, including the original node if it remains available. Failure of the destination after release can therefore change the actual receiving node. No mechanism extends the scheduled end or starts a second simultaneous publisher.

| Receipt phase | Meaning |
| --- | --- |
| `waiting` | The source retains its claims while waiting for the destination. |
| `ready` | The receiving process has acknowledged. The owner still needs to recheck. |
| `releasing` | The owner has accepted the move and is closing its sender. |
| `released` | The original generation has released its claims. No replacement has claimed yet. |
| `claimed` | A new process has acquired the show. Sending is unconfirmed. |
| `sending` | The requested node reported sending. |
| `fallback` | A different node reported sending. |
| `cancelled`, `expired`, `aborted` | The move was withdrawn, timed out or could not finish. Check current show status. |

## API and deployment

Back up the team database and private route configuration. Drain old installations and update the service, supervisors and desktop together. [Check the database](team-upgrades.md) for schema 28 before starting the updated service. Schema 25 adds [team alerts](team-alerts.md). Schema 24 adds [answer stop receipts](team-withdrawals.md). Schema 23 adds [team answer history](team-answer-history.md). Schema 22 adds [shared reply review](team-replies.md). Schema 21 adds [comment shortlists](comment-shortlists.md). Schema 20 adds per-output confirmation. Schema 19 adds the receiver capability flag and transfer history. Previous registrations do not automatically qualify. Restart updated supervisors with their matching workers. Rollback requires the matching earlier backup and binaries.

Use the authenticated `POST /v1/team` endpoint. Read the current show ID and generation from the calendar. The following are three separate request bodies for a hypothetical show.

```json
{"operation":"transfer_options","id":42,"generation":1}
```

```json
{"operation":"transfer_show","request":{"show":42,"generation":1,"target":7,"request_id":"f69d86cabd8a49a19e07ecc5c9c45c19"}}
```

```json
{"operation":"cancel_transfer","id":42,"generation":1,"transfer":123}
```

Use a fresh 32-character hexadecimal request ID for each distinct move. An identical retry from the same administrator returns the original receipt. Reusing the key with different parameters is a conflict. The cancellation field `transfer` is the receipt ID returned by the service. The latest receipt is on the calendar, and the run history includes up to 100 recent receipts across the show. The API does not return the receiver's private registration ID in a transfer receipt.

## Local verification

The default tests cover role-based buttons, explicit confirmation, retry identity and stale generation handling. For the [integration exercise](../apps/team-server/tests/tenancy/transfer.rs), use a disposable PostgreSQL cluster and local FFmpeg tools. The test starts two real playout supervisors on one PC. It also supplies a synthetic registration to exercise timeout, administrator revocation and a missing receiver after acknowledgement. It does not use a public platform.

```powershell
$env:ORANGE_TEST_PG_BIN = (Resolve-Path -LiteralPath target/postgres-tests/pgsql/bin).Path
$env:ORANGE_TEST_OLD_TEAM_SERVER = (Resolve-Path -LiteralPath target/portable-0.2.177/orange-team-server.exe).Path
$env:ORANGE_TEST_TEAM_SERVER = (Resolve-Path -LiteralPath target/portable-0.2.182/orange-team-server.exe).Path
$env:ORANGE_TEST_TRANSFER_TOOLS = (Resolve-Path -LiteralPath target/interop/tools/ffmpeg/ffmpeg-9.0.2-essentials_build/bin).Path
cargo test --workspace --locked --test tenancy -- postgres_membership_revocation_and_draft_isolation --ignored --exact --test-threads=1 --nocapture
```

Inspect the **Transfer evidence** line. The fixture decodes the original and protected outputs, verifies silent backup, checks the three metered generations and confirms that stopping the show releases its claims. Real multi-machine recovery and end-to-end platform playback remain separate acceptance tasks.

To repeat the broader regression recorded in [the release evidence](evidence/windows-0.2.110-node-transfers.json), also set the following before running the same test. This adds the [model dispatch](model-dispatch.md) and [scene failover](booking-checks.md#reproduce-the-checks) exercises in the same isolated cluster.

```powershell
$env:ORANGE_TEST_DISPATCH_TOOLS = $env:ORANGE_TEST_TRANSFER_TOOLS
$env:ORANGE_TEST_SCENE_TOOLS = $env:ORANGE_TEST_TRANSFER_TOOLS
$env:ORANGE_TEST_SCHEDULE_EVIDENCE = (New-Item -ItemType Directory -Path "target/interop/transfers-$([guid]::NewGuid())").FullName
```
