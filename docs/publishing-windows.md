# Set independent publishing windows

Use **先录后推** to start a recording with the network routes reserved. An operator can approve different start and stop times for separate destinations in the same session. For example, arrange a landscape programme from 19:30 to 20:30 and a portrait programme from 20:00 to 20:15. The local recorder can run before, during and after both windows.

## Set up a window

1. Start the [deferred session](timed-publishing.md). Verify the live programme, audio, target numbers and credentials. Select **选择推流目标** or **调整推流目标**. Tick only the additional destinations for this window. If another action is already armed, use **新增定时安排…**.
2. Choose **按指定时刻执行** if the picker is not already visible. Set the local start date and time. Select **同时安排停推** and check the separate stop picker. Both instants must be in the next 24 hours and the end must follow the start. Shortcuts fill a fixed stop time relative to the selected start. If you edit the start afterwards, review the end again.
3. Confirm the destination numbers, dates and UTC offsets. Choose **确认推流时段**. Each destination can belong to only one pending group. To give two routes different end times, approve them as separate groups.
4. Inspect the pending list. The toolbar gives the next action and a count when several are waiting. **取消安排** removes one pending action. It cannot remove the stop protection of a window already on air. **立即结束时段** stops only that window's routes. To change a future window, cancel and review it again.

**A background session can send the live camera, microphone and other programme content.** Confirm the sources before leaving the desk. A change to the reviewed programme, recorder or upstream connection can cancel an unstarted window. Other pending starts can also be invalidated if they rely on the same changed programme. When a start is cancelled or missed, its paired stop is discarded.

## Timing and interruptions

The worker arms both deadlines at approval. A start never runs at or past its cutoff. At each check it processes due stops before starts. Connection setup, keyframe waiting and retries do not move the end. At the cutoff, only that group's routes are disabled. The worker enforces the stop even if the source has gone away. A large clock jump cancels future starts and closes active windows.

An explicit manual route stop also cancels outstanding starts, just as it does for a single scheduled action. An early end from a specific window leaves other groups alone. If only some of the group's routes are manually stopped, the original end still applies to those remaining. A cutoff cannot turn a manually stopped route back on.

History pairs the approved start and end by revision and includes the route numbers, requested instants and actual local decisions. It excludes server addresses and stream keys. Verify the player and any platform-side stop separately. A platform can continue showing buffered content after the local sender stops.

## Reproduce locally

Use a fresh disposable profile for both `LOCALAPPDATA` and `ORANGE_OUTPUT_TEST_HOME`. Point `ORANGE_TEST_PROGRAM_WORKER` and `ORANGE_TEST_MEDIA_WORKER` to the packaged media worker.

```powershell
cargo test --workspace --locked --bin orange-media-worker -- publication::
cargo test --workspace --locked --bin orange-streaming -- staggered_route_windows_continue_from_a_single_recording_while_detached running_window_only_ends_early_with_an_explicit_stop --ignored --test-threads=1 --nocapture
```

The first case starts and stops two overlapping windows while the studio is detached. It checks separate approvals, cancellation of one group, rejection of overlapping reservations, new start and stop times, sender continuity and decoded recordings. The second starts a window, rejects stale and generic cancellation requests, then explicitly ends the window while recording continues.
