# Withdrawing a team answer

An operator can stop a single selected viewer answer while keeping the programme on air. A compatible team node also watches for provider deletion, a ban, loss of authorisation or an explicit disconnection that clears the comments. This works for [operator-written answers](team-replies.md) and reviewed model answers.

## Operator workflow

1. Open **团队直播中控** on the sending show. In **YouTube 观众评论**, find the internal comment and command numbers. The console lists controls for eligible recent selections.
2. Choose **撤回这条选答**. This requests an immediate stop of that selection. It leaves the public chat message alone. A recurring script or a different answer keeps its own playback state.
3. A queued answer can be cancelled before dispatch. A claimed answer may already be generating text, waiting for approval, synthesising or speaking. A withdrawal request alone cannot establish silence. Look for **节目端停声已确认** and check the sound at the receiver.
4. Open **查看执行记录** and **查看选答记录** for the same generation to see the confirmed stop position. See [team answer history](team-answer-history.md) for export and timebase details.
5. If a stop is unconfirmed and material must end immediately, use the general **打断本场播报** control or the appropriate emergency cover. Check the active turn first. Those broader controls can affect other content.

Read the [operator guide](../packaging/windows/team-service.md#撤回一条团队选答) for the Chinese labels. Stopping a response cannot remove audio already in a receiver, recording or platform cache. A provider event that never reaches the collector cannot trigger a stop. A dispatched model call still counts towards usage.

## Dispatch and timing

The service verifies the team, role, scheduled show, generation, original comment and command receipt. A stale or mismatched request cannot address a new selection. Old nodes may only support cancelling queued requests. The [supervisor](../apps/team-server/src/playout/withdrawals.rs) checks active and newly issued answer receipts between normal lease renewals. It verifies that the node and runner still own this generation. No extra queries are needed when there is no eligible answer.

Active checks are spaced by at least 75 ms within a 450 ms heartbeat window. The next renewal bounds each optional query. Database delays, network faults and a transition between control snapshots can delay or prevent a stop. The withdrawal message cannot renew a lease or acknowledge an ordinary operator command.

The [voice worker](../apps/media-worker/src/live_voice.rs) checks the receipt and abandons the matching turn under the same lock. The next role block clears the old caption and mouth activity. If necessary it releases the last sample over at most 144 samples at 48 kHz. Media playback and other audio sources continue. The [release boundary](../apps/media-worker/src/live_voice/release.rs) is reported after encoder submission.

A second stop or an emergency cover can arrive before submission. The worker retains the original withdrawal receipt and timing, and a hard stop suppresses the fade. If no output accepts a block, the receipt stays pending. The worker retries with silence and never repeats the old audio. [Local interruption statistics](interruptions.md) exclude team withdrawals.

The archive attaches a silence receipt only to an observed withdrawal with a matching cancelled turn. The following values describe different parts of the path.

| Field | Meaning |
| --- | --- |
| `receipt` and `turn` | Supervisor command number and the matching voice generation |
| `sample_48k` | Programme position after the release ramp, relative to the current playout generation |
| `release_samples` | Length of the applied ramp, possibly zero |
| `had_audio` | Whether the previous role block provided a final sample for release |
| `stop_us` | Monotonic time from the worker's cancellation to submission of the release block |
| `encoded_at_ms` | Worker wall-clock time in Unix milliseconds, useful for same-host comparisons |

The supervisor and console receive the confirmation later. Avoid subtracting wall clocks on separate systems without an independent clock check. A silent acknowledgement concerns the selected role, so other programme audio can still be audible.

## Protocol and upgrade

Back up the database and private route configuration before applying [schema 24](../apps/team-server/src/answer_silence.sql) and [schema 25](team-alerts.md). Upgrade the service, supervisors, workers and desktop together. Rollback requires the earlier matching backup and binaries. Existing history has no retroactive acknowledgement.

An operator or administrator can send this decision to the team endpoint. Use values from the same active console response, checking `can_withdraw` on the selected row first.

```json
{
  "operation": "audience",
  "show": 12,
  "generation": 3,
  "decision": { "kind": "withdraw_answer", "comment": 48, "receipt": 93 }
}
```

A conflict means the selection or schedule has changed. Refresh the console before taking any further action. For the read-only `answer_history` request, send the HTTP header `x-orange-answer-silence: 1` to include optional `silence` objects. Omitting it preserves the previous archive schema. The desktop requests the extended records automatically.

## Local verification

Use the [team test setup](team-answer-history.md#reproduction-on-windows) with a disposable PostgreSQL cluster, matching packaged workers, a Mandarin voice and FFmpeg. The local trial needs no microphone, model or platform login.

```powershell
cargo test --workspace --locked -- team_withdrawal
cargo xtask package-portable
$env:ORANGE_TEST_PG_BIN = (Resolve-Path target/postgres-tests/pgsql/bin).Path
$env:ORANGE_TEST_TEAM_SERVER = (Resolve-Path target/portable-0.2.182/orange-team-server.exe).Path
$env:ORANGE_TEST_REPLY_TOOLS = (Resolve-Path target/interop/tools/ffmpeg/ffmpeg-9.0.2-essentials_build/bin).Path
$artifacts = cargo test --workspace --locked --bin orange-team-server --no-run --message-format=json
$helper = $artifacts | ConvertFrom-Json | Where-Object { $_.target.name -eq 'orange-team-server' -and $_.profile.test -and $_.executable }
$env:ORANGE_TEST_SHORTLIST_COLLECTOR = $helper.executable
cargo test --workspace --locked --test tenancy -- postgres_team_withdrawal_releases_only_the_selected_answer --ignored --exact --test-threads=1 --nocapture
```

The [on-air exercise](../apps/team-server/tests/tenancy/withdrawals.rs) generates a repeating 500 Hz bed, mixes a speaking 2D presenter with captions and decodes landscape and portrait loopback streams. It exercises provider removal, a ban, 20 operator withdrawals and clearing the source. It checks old requests against a newer active answer, looks for remaining speech and captions after each stop, and verifies archived receipts after chat cleanup. The [model exercise](../apps/team-server/tests/tenancy/answers.rs) also checks automatic cancellation while a draft awaits approval.

These local measurements cannot establish real provider notification delays, audible latency on a public player, physical node failover or native macOS performance.
