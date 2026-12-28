# Retry one team output

The team console in Orange Streaming 0.2.167 can shorten a reconnect delay for one destination of an on-air show. It uses the existing media worker timer. Other senders, programme timing, the current scene, host state and any open alert stay independent.

## Operator workflow

1. In **团队工作台**, find the affected room and currently sending schedule. Confirm the destination in the [alert inbox](team-alerts.md). Check that the receiver is ready and that its address, access and certificate settings are correct.
2. Choose **打开团队直播中控**. Find the row with the correct destination and an estimated countdown. An operator or administrator can choose **立即重试** once. A scene without a host and a show on standby both support the action. Leave other outputs running.
3. Check the receipt. An accepted retry means the worker skipped the rest of one delay. The remote endpoint can still refuse the new connection. Check the new connection number, video progress, [receiver observations](recovery.md) and playback. Acknowledge the alert separately and use [show review](alert-review.md) to inspect its outcome.
4. If the timer has changed, refresh the console. A different operator may already have acted. The control disappears while connecting or waiting for a keyframe. Automatic retries continue after 1, 2 and then 4 seconds per failure. A successful media delivery resets the backoff.

The team controls apply to a schedule in the sending state. A show still waiting for its first working output relies on automatic retries. The estimated time can lag the publisher while telemetry and requests travel between machines. A late click cannot interrupt a working connection.

## Compatibility and scope

Update the team service, supervisor, media worker and desktop together. Schema 25 and existing scene files stay unchanged. The [worker](../apps/media-worker/src/meter.rs) advertises a timer only while the sender is sleeping. The [supervisor](../apps/team-server/src/playout.rs) promotes the worker capability to a team capability. An older worker or supervisor leaves automatic retries in place without advertising the manual action. Existing desktops can ignore the optional field.

Read the authenticated `console` response. A destination may include `retry.remaining_ms` and `retry.wait`. Copy the entire wait object from the same show and generation. Never infer a ticket from the number of failures. Submit a normal `live_cue` request with a fresh request ID. The following values are illustrative.

```json
{
  "operation": "live_cue",
  "id": 42,
  "generation": 3,
  "request_id": "9087ba83419840b692abd5c171a1e876",
  "cue": {
    "kind": "retry_output",
    "wait": {
      "show": 42,
      "generation": 3,
      "destination": "wide",
      "ticket": 17
    }
  }
}
```

- The [service](../apps/team-server/src/control/retry.rs) checks team membership, permissions, current lease and the timer against the latest status. The server subtracts the age of that status. The [desktop](../apps/desktop/src/team/console/retry.rs) continues counting down locally.
- The schedule lock serializes concurrent requests. If a response is lost, repeat the same body with the same request ID. A second request for that timer cannot create another cue. The audit stores the generation, wait and receipt IDs without the destination name, URL or stream key.
- The worker claim checks membership again and expires a queued retry when the timer changes. The final [sender check](../apps/media-worker/src/output/retry.rs) consumes a matching pending timer before its local deadline. A claimed request without a confirmed result stays unconfirmed. Check the actual output before acting.
- A viewer cannot submit the cue. A foreign schedule is treated as absent. Refresh on conflict. Reuse of an old offer after transfer, successful connection, timer expiry or a newer retry cannot wake another delay.

## Reproduce on Windows

Run the [local team exercise](team-alerts.md#reproduce-on-windows). It requires temporary PostgreSQL, FFmpeg, the 0.2.164 upgrade fixture and the current portable binaries. The [integration test](../apps/team-server/tests/tenancy/alerts.rs) starts a scene without a host and two local RTMP receivers. It stops one receiver and races two operator requests through separate service instances. A successful command leaves the incident active while the receiver is still offline.

After one service exits, the test restores the listener during another wait and drives **立即重试** with pointer input in the [desktop test](../apps/desktop/src/team/console.rs). It compares the receipt with the new connection, checks the unchanged healthy connection, decodes the healthy video and audio, and checks audit counts. The same run covers wrong target, wrong generation, invalid scope, stale request, viewer and foreign-team requests.

The [development log](progress.md) records local timings. These checks do not measure public playback, cross-machine latency or long-duration behavior.
