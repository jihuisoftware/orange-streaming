# Adjust a live playlist hold

A presenter needs another half minute to finish an answer. During a fixed hold, open **场景轮播** in the independent studio or a Windows scene room. Find **本次停留** and choose **+30 秒**. The current picture stays on air. The prepared successor stays loaded. Every later visit uses the reviewed timings.

## Work with remaining time

- Add or subtract 1, 5, 30 or 60 seconds. Hover over a choice to see the new total and estimated time left. **本次停留** is the total for the current visit. The countdown shows the remaining time before the next automatic take can begin.
- For example, after 8 seconds of a 20-second hold, **+5 秒** sets the total to 25 seconds and leaves 17 seconds. **恢复计划 20 秒** returns to the original total if that deadline is still ahead. It does not start a fresh 20-second countdown.
- You can adjust while paused. The countdown stays frozen until **继续轮播**. A desk can disconnect and rejoin while the worker keeps the new deadline. The edit never changes saved room or template data.
- A shorter duration must still leave time on the clock and must exceed the delay of a linked card. That protects the card's start, not its full display time. A line that has already started speaking can still delay an automatic take. Media playback, planned fades and independent session timers keep their own clocks.

## Availability

Only a running fixed-duration visit with a successor offers these buttons. They disappear during transitions, after an early advance, at expiry and on the final automatic shutdown hold. A [scheduled start](timed-playlist.md), [operator hold](operator-holds.md), media end, slideshow end or layer countdown continues to use its own controls. To keep the last scene on air, use [取消自动下播](playlist-end.md) before the shutdown deadline.

The worker checks the current run, visit revision, standby state and programme clock under one lock. A stale click, a repeated command or a request that arrives after expiry cannot retime the next visit. Refresh the current reading before trying again. To leave a fixed scene immediately, use **提前切入下一项** after preparation completes.

## Review and reproduce

Look for **已调整本次停留** in session history. In a diagnostic export, a `playlist` event with phase `retimed` contains the prior total in `retimed_from`, the new total in `wait.seconds` and the command position in `sample_48k`. As with all playlist waits, the event's index and target identify the upcoming scene. The edit applies to the picture still on air.

Run `cargo test --locked --workspace -- retime`. The [native playlist checks](native-playlists.md) also exercise the packaged worker. The receiver case starts a two-item list at a local time, changes 3 seconds to 4 on one visit and 3 to 2 on the next, then reconnects the desk. The repeated first item lasts the original 3 seconds. Decode both local receivers and the recording at 25 and 30 fps to check each boundary.
