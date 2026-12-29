# Schedule a change to live destinations

Use this in a running **先录后推** studio session. For example, start recording before an event, enable two reviewed destinations at 20:00, then schedule one to stop at 21:00 while the other continues. Different destinations can have [independent publishing windows](publishing-windows.md). The worker does not start a new session or operate the platform's own live control page.

## Choose the action

1. Set up the recording and all destinations. Select **先录像，手动开始推流**, run preflight and explicitly start recording with sending disabled. For an external RTMP relay, wait until the upstream programme is arriving and the recording time advances.
2. In **先录后推**, choose **选择推流目标** or **调整推流目标**. Check the destination numbers, orientation, current picture, microphone, system audio and active cards. To start sending, select the additional routes. To stop sending, deselect routes that should stop. Keep all others unchanged. You can also use **停止全部推流…**.
3. Select **按指定时刻执行**. Enter a local time within the next 24 hours. Check the date, UTC offset and route selection. Each selection either starts or stops routes. A scheduled start can also include a fixed cutoff.
4. Choose **确认定时开推** or **确认定时停推**. Verify the pending action, numbered routes and countdown. Use **取消定时推流操作** to revoke it. Use **新增定时安排…** for other targets. A destination with a pending action cannot be reserved twice.

**An approved start can transmit live audio and video while the studio window is closed.** The picture and audio can change naturally as cameras, files, presenters and the external source continue. Check permissions and the actual incoming content before leaving. A reservation does not freeze the video. The platform may require another confirmation or impose its own delay.

## What the worker checks

- A start requires an up-to-date review, an active recording, a ready programme and a valid time. The worker compares the reviewed state while waiting and again at execution. A scene change, a new mixer revision, changes to reviewed graphics, standby, recording failure or a replaced upstream connection can cancel the start. A cancellation does not resume automatically. Check the current state and confirm again.
- A background handoff can invalidate an empty card slot to prevent late work from appearing. The worker accounts for that exact empty-slot revision change only. Removing a visible card still invalidates the review.
- If a start is missed by more than two seconds or the wall clock jumps by more than two seconds relative to elapsed time, the worker cancels the start. A scheduled stop takes effect immediately on a detected clock anomaly or a missed deadline. Stopping does not require a healthy input.
- Immediate stops remain available. A manual stop cancels pending starts. A scheduled stop can only remove the approved routes and cannot turn a manually stopped route back on. Ending the whole session also ends pending actions. No action is saved for a future session.
- The worker checks scheduled changes every 100 ms. The history records the action, target numbers, requested instant and outcome. An executed action includes the local decision time. This precedes connection, first keyframe, transport buffering and player display. Check the [actual sender status](studio-output.md) and the platform player as separate steps.

## Reproduce locally

Use disposable profiles, pointing `LOCALAPPDATA` and `ORANGE_OUTPUT_TEST_HOME` at the same new directory. Point `ORANGE_TEST_PROGRAM_WORKER` and `ORANGE_TEST_MEDIA_WORKER` at the packaged media worker. Use a fresh profile for each invocation.

```powershell
cargo test --workspace --locked --bin orange-media-worker -- publication::
cargo test --workspace --locked --bin orange-streaming -- scheduled_publication_rechecks_approval_then_stops_one_route_in_background timed_relay_requires_the_original_ingest_and_a_new_confirmation_after_reconnect --ignored --test-threads=1 --nocapture
```

The first integration test cancels a pending action, changes the mixer during a second review, then detaches for a two-route start and a one-route stop. The second test interrupts an upstream RTMP input and verifies that a new connection requires its own approval. Both exercises use local receivers and decode the recordings. No public account is involved.
