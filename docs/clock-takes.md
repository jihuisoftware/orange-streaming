# Switch to a scene at a local time

Use **指定时刻** for a one-time change in a running scene session. For example, prepare the product demo before 20:00 and let the local media worker start its transition at 20:00. The studio and [Windows room controls](room-switching.md) share the same review and trigger.

## Schedule

1. Start a scene recording or live programme. A recording alone is enough. Stop any existing scene playlist or automatic take. Prepare the next scene, select the transition and click **预载预览素材**.
2. Once ready, choose **指定时刻**. Select **今天** or **明天** and enter a 24-hour time such as `20:00` or `20:00:05`. **下一整分**, **下一整点** and **填入 5 秒后** fill a specific date and second. The time stays fixed while you review it.
3. Choose **安排切场…** and check the displayed date, time, UTC offset, scene, transition and capture sources. **确认自动切场** starts the selected capture devices immediately. The worker checks the time again after activating the inputs. Allow enough time to complete the review and device checks.
4. Verify the armed target and remaining time. You may now leave the desk while the media worker keeps running. **取消自动切场** cancels the take. **立即切入已安排场景** takes the approved copy early. Editing a preview or pressing F9 cannot substitute a different scene.

The preload expires after 60 seconds if unused. Once armed, the schedule is independent of that preload. It lasts for this session only. It cannot start a stopped programme or survive a worker restart. External RTMP relay and supervised team jobs retain their own controls. The clock option is shown only when the attached worker advertises support.

## Timing and cancellation

- The desktop resolves local time to an absolute instant up to 24 hours ahead. Past times never roll into tomorrow. Nonexistent or ambiguous local times during daylight-saving changes require a different selection. A later time zone change keeps the approved instant and displayed offset.
- The worker checks the deadline on programme frames. The first eligible tick at or after the selected time starts the transition on both layouts and the audio mix. The end of an effect can be later. Media pausing and closing the window do not stop the clock. Use **确认后计时** instead to count programme time from acceptance.
- Entering standby cancels the take. If the worker misses the instant by more than two seconds, or the system clock departs from elapsed monotonic time by more than two seconds, it cancels instead of playing a late cue. A target that fails its final media or capture check leaves the original scene on air.
- History and the session export include the scheduled UTC second and original offset, the actual trigger time in Unix milliseconds, the programme sample and whether the take was early. The offset shown in milliseconds measures the local trigger decision. Platform buffering and playback are separate.

## Reproduce on Windows

Run the first two commands for local tests. For the receiver tests, use fresh isolated directories for `LOCALAPPDATA` and `ORANGE_OUTPUT_TEST_HOME` pointing at the same profile. Point `ORANGE_TEST_PROGRAM_WORKER` and `ORANGE_TEST_MEDIA_WORKER` at the packaged media worker and `FFMPEG_BIN` at the directory containing FFmpeg and FFprobe.

```powershell
cargo test --workspace --locked --bin orange-media-worker -- scenes::automation::
cargo test --workspace --locked --bin orange-streaming -- production::automation::
cargo test --workspace --locked --bin orange-streaming -- fixed_local_time_switch_runs_detached_and_matches_received_frames windows_room_clock_take_respects_cover_cancel_and_manual_advance --ignored --test-threads=1 --nocapture
```

The studio test delays confirmation, detaches the desk and checks the worker's journal against every decoded frame of both RTMP receivers and an MP4 at 25 and 30 fps. The room test checks cancellation, a stale revision, emergency cover, manual advance after reopening the controls and no second take. Clock changes and missed deadlines are simulated in tests without changing the host clock.
