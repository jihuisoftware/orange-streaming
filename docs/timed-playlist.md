# Start a scene playlist at a local time

Use this when a running show has a holding screen and the first segment should start at an announced time. The initial recording or broadcast must already be running. This schedules one playlist inside that session. It cannot start a worker, a platform channel or a stopped session.

## Rehearse

1. Start a local scene recording. In the studio output controls or the Windows room desk, open **场景轮播**. Prepare the order, transitions, holds and number of rounds. The current picture can be separate from every entry in the list.
2. Select **定时开始轮播**. Choose today or tomorrow and enter a 24-hour local time such as `20:00:05`. The shortcuts fill a fixed value. Inspect the date, clock time and UTC offset. The [same local-time rules](clock-takes.md) apply to a single scheduled take. The chosen time must be in the next 24 hours. Repeated or nonexistent local times require a different selection.
3. Choose **核对轮播…**. Review the first scene, all later entries and device bindings. Confirm display and reading rights separately for any linked cards. If needed, approve [automatic shutdown](playlist-end.md) for the final hold of a finite playlist.
4. Choose **确认定时轮播** or **确认定时轮播并自动下播**. The worker begins preparing the first item immediately, including any required capture subscriptions and narration synthesis. Leave enough lead time. The current programme remains live until the transition starts.
5. Check the target and preparation state. Once the first item is ready, **立即开始轮播** starts the approved list early. **停止轮播** cancels it and its optional end action while leaving the current programme on air. Pause becomes available after the first transition. **取消自动下播** removes only the shutdown action.

## What happens after confirmation

The approved instant applies to the first entry of the first round only. A transition starts on the first eligible programme frame at or after that instant. Fixed holds then use programme time from the end of the transition. Timer and media holds keep their existing starting points. Repeats do not wait for another day.

The local worker continues when the desk detaches. Existing [room and studio rules for cards and narration](room-playlists.md) still apply. Standby cancels the run. A time change of more than two seconds relative to elapsed time, or a delay of more than two seconds past the target, cancels the pending launch and any final shutdown. A late loader cannot revive it. If the first scene fails to prepare, the current programme stays live.

The live toolbar and room overview identify the pending start. The first visit's journal entries record the target UTC second, original offset, actual trigger time, manual advance flag and programme sample. The time, manual action and shutdown permission never enter the saved playlist, room transfer or preset. Sessions without the clock capability retain immediate start.

## Local verification

From the workspace root, use an isolated disposable directory for both `LOCALAPPDATA` and `ORANGE_OUTPUT_TEST_HOME`. Point `FFMPEG_BIN` at the directory containing FFmpeg and FFprobe. Set `ORANGE_TEST_PROGRAM_WORKER` and `ORANGE_TEST_MEDIA_WORKER` to the packaged media worker.

```powershell
cargo test --workspace --locked --bin orange-media-worker -- scenes::playlist::tests::timing::
cargo test --workspace --locked --bin orange-streaming -- production::playlist::timing::
cargo test --workspace --locked --bin orange-streaming -- scheduled_playlist_runs_two_rounds_after_studio_detaches timed_room_list_can_cancel_start_early_and_finish_on_its_own --ignored --test-threads=1 --nocapture
```

The studio test delays approval and detaches before the scheduled time. It compares four cuts against every decoded frame of two RTMP receivers and a recording at 25 and 30 fps. The Windows room test checks cancellation and stale commands, then advances a second run early and waits for automatic shutdown. Tests for missed deadlines use a simulated expired deadline without changing the host clock.
