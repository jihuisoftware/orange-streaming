# Record a fixed time window

A recording window sets the start and finish together. Use it during an existing local broadcast to record a particular interview or performance. The media worker owns both times even if the desk disconnects. The schedule can also run while an external RTMP relay is waiting for its publisher.

## Review one window

1. Start a session with a publishing destination. If a recorder is active, stop it and wait for the file to close. Choose **选择目录并设置录像…** in the independent studio or **设置并开始本地录制** in a Windows room.
2. Select the recording folder, container, canvas, segment length, reserve and retention settings. Review the recording mix. Private audio and a clean picture can differ from the live broadcast.
3. Enable **定时开录** and select **指定录制时段**. Choose today or tomorrow and enter local start and end times. Both must be in the next 24 hours. The finish must follow the start. Choose tomorrow explicitly when crossing midnight. The picker rejects nonexistent or ambiguous local times.
4. Choose **检查定时开录设置**. The desktop probes the folder and binds the result to both times, settings, session, previous recording run and schedule revision. Confirm within 30 seconds. **确认录制时段** approves both endpoints. With rolling retention the button also mentions automatic deletion.
5. Verify the displayed dates and times. To change a pending window, use **取消定时开录** and approve a replacement. For a relative start without a fixed finish, use [倒计时](recording-start.md).

## During the window

The worker checks the directory again and waits for valid audio and video headers and the next keyframe. The first picture can be later than the selected start. A pause, a segment change or an upstream interruption consumes time. None extends the finish. If no keyframe arrives, the run can finish with no file. A late publisher can still go live without restarting the expired recording.

You can stop the recorder early. A separate [stop countdown](recording-timer.md) cannot replace or remove the fixed end. When the window ends the worker stops admitting new packets, drains accepted data and closes the file. Storage latency can delay finalization. Publishing, scene controls and the session timer stay independent. Ending the session cancels a pending window.

## Clock and history

The desktop resolves each local time to a specific UTC instant. The worker compares wall time with elapsed time from approval. It rejects a late request and skips an approved start missed by more than two seconds. It never starts after the selected end. A clock discrepancy over two seconds cancels a pending start or closes an active run. A monotonic upper bound also prevents a backward adjustment from extending the recording. Check the clock before rearming.

The session export includes the schedule revision, selected endpoints, observed start and closure reason. It excludes the approved directory from timer events. A start event confirms that the recorder was requested. Check the actual recording parts for successful media writes.

## Reproduce

Run `cargo test --locked --workspace -- recording_window` for validation and clock guards. Use the isolated profile, FFmpeg and matching media worker described in [the recording timer guide](recording-timer.md).

```sh
cargo test --locked --workspace --bin orange-streaming -- --ignored --nocapture --test-threads=1 recording_window
```

The studio trial decodes the portrait recording and both loopback streams after the whole window runs detached. The room trial pauses a second recording and attempts to replace the cutoff. The relay trial connects an upstream only after the recording has expired.
