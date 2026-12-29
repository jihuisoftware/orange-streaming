# Model preference for a team booking

Starting with Orange Streaming 0.2.109, an operator can ask the scheduler to prefer a worker that recently reported a specific local model. This applies to the first generation of a presenter show. It does not require a model for ordinary streaming, reserve GPU memory, send a question or warm up a model.

## Set up a route

Back up the team database and the private route profiles before upgrading. Drain existing supervisors, then update the service, desktop and playout nodes together. [Schema 18](../apps/team-server/src/model_dispatch.sql) adds a booking preference, a decision for each generation and the built-in presenter digest for each worker. Existing bookings have no preference. Roll back with the matching database backup and application versions.

On a participating node, set `"preflight_models": ["demo:3b"]` in its private route profile. Replace the example with the exact local tag you want to advertise. Restart the supervisor. Only the configured subset of installed tags is reported. See [node configuration](booking-checks.md#node-configuration-and-upgrade) for the limits and refresh interval. A dashboard request cannot query a model endpoint directly.

## Schedule a presenter show

1. In **团队工作台**, open a saved room with a presenter. Choose **查看或刷新开停播排期**, a route, the start time and duration.
2. Enter the full tag in **问答模型（可选）**. Use **检查排期条件** to inspect workers. Entering the tag alone leaves the booking unchanged. A worker needs a recent positive result and all required primary capabilities. A tag on one worker cannot be combined with a capture grant on another.
3. Select **本次优先由已安装该模型的执行端开播** to use this preference for the booking. Recheck after changing the room revision, route, time, duration or tag. Those changes clear the selection. A successful booking also clears it. Retrying an unchanged submission after a communication error preserves its request ID.
4. Submit the saved revision. The tag becomes part of the team schedule. Use only a model tag in this field. Never paste an address, password or stream key.
5. During playout, compare the historical assignment in **查看执行记录** with the current model status. When the worker reports the tag as present, **填入排期模型** in the live console copies it into the model field. It sends no question. Operators can choose another available model and use the normal review controls.

A graphics-only scene cannot carry a model preference. A tag reported by the local service does not establish that a particular model fits in memory or can generate a suitable reply.

## How selection works

The [claim loop](../apps/team-server/src/playout.rs) keeps the normal team, node, source, destination and publisher lease checks. It compares actual, individual worker registrations against the **frozen** actor, scene, capture and voice settings. It uses the same [candidate check](../apps/team-server/src/schedule/preflight.rs) as the booking preview. An available model needs a matching tag from the same route, node and process. Worker heartbeats expire after 15 seconds and model reports after 90 seconds.

| Decision recorded for a generation | Meaning |
| --- | --- |
| `matched` | The claiming worker satisfies the primary requirements and reports the requested local tag. |
| `fallback` | No eligible peer reports the model. Normal claim rules apply immediately. Bookings lasting at most three seconds also skip waiting. |
| `timeout` | A matching peer appeared available but did not claim within the first three seconds of the scheduled window. Another eligible worker can now claim. |
| `recovery` | A replacement generation bypasses model preference. The normal takeover protections still apply. |
| Omitted | No preference was requested, or the record predates this feature. |

While yielding to a matching peer, a supervisor commits its heartbeat without incrementing the show generation or claiming a room or destination. The preference window uses service time and begins at the scheduled start. It does not restart when a process joins late. Worker polling, rendering and connection setup take additional time. Three seconds is the limit on preference waiting, not a promise of visible video within three seconds.

A change to the live model report never evicts the current publisher. The decision stored for an earlier generation stays intact. The preference neither bypasses quotas nor causes model calls. Missing reports do not give a worker priority. If no worker can meet the normal playout conditions, the show remains subject to the existing queue and expiry rules.

An administrator can also [move a live show to another node](node-transfers.md). The destination list reports matches for the preferred tag. Transfers follow recovery policy and do not wait for a model.

## API

Use the existing authenticated team endpoint. The optional field is inside `booking`. The caller must be a team operator or administrator.

```json
{
  "operation": "book",
  "booking": {
    "room": 7,
    "revision": 4,
    "route": 11,
    "request_id": "ad81fe797a1143c9bd3c4fc76dc1a133",
    "start": 0,
    "duration_secs": 1800,
    "preferred_model": "demo:3b"
  }
}
```

Use a new request ID for each distinct submission. An identical retry returns the original show. Using that ID with another tag or removing the preference is a conflict. Omit `preferred_model` for ordinary scheduling. The [read-only check](booking-checks.md#api-contract) still uses `check.model` and does not create a preference.

Booking and calendar responses can contain `preferred_model`, `model_dispatch` and `model_state`. The last field describes the current worker's latest report. The `runs` response preserves `model_dispatch` per generation. No full model inventory is included.

## Reproduce the local checks

The standard suite runs with `cargo test --workspace --locked`. The [dispatch fixture](../apps/team-server/tests/tenancy/dispatch.rs) uses two local supervisors, disposable PostgreSQL and independent landscape and portrait FFmpeg receivers. It supplies synthetic inventory rows. No actual model service or platform account is required.

```powershell
$env:ORANGE_TEST_PG_BIN = (Resolve-Path -LiteralPath target/postgres-tests/pgsql/bin).Path
$env:ORANGE_TEST_OLD_TEAM_SERVER = (Resolve-Path -LiteralPath target/portable-0.2.177/orange-team-server.exe).Path
$env:ORANGE_TEST_TEAM_SERVER = (Resolve-Path -LiteralPath target/portable-0.2.182/orange-team-server.exe).Path
$env:ORANGE_TEST_DISPATCH_TOOLS = (Resolve-Path -LiteralPath target/interop/tools/ffmpeg/ffmpeg-9.0.2-essentials_build/bin).Path
cargo test --workspace --locked --test tenancy -- postgres_membership_revocation_and_draft_isolation --ignored --exact --test-threads=1 --nocapture
```

Check the **Dispatch evidence** line for the decisions, claim timings and decoded frame counts. The test changes a model report during playout, terminates only its own selected supervisor and checks the replacement. It then simulates a nonresponsive matching peer and an expired report. The measured recovery time ends when the service observes sending. Real hardware, separate physical machines, model performance and live platform playback require their own acceptance runs.
