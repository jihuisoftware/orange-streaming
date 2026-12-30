# Picture alerts in a live session

Open **画面提醒** in the studio output controls or the local room's live mixer. The worker checks the composited picture immediately before encoding. A healthy connection can still carry a black picture. To check what viewers actually receive, open the platform player separately.

1. Select **仅黑屏** to flag a near-black picture, or **黑屏或静止** to also flag unchanged pictures. Use black-only for slides, still cameras or product photos that intentionally stay on screen. Checks start disabled for each new session.
2. Set the duration to 3, 5, 10 or 30 seconds. Landscape and portrait publishing have independent controls. Publishers sharing one canvas share the same picture check. Recording follows its own output, including a clean view without overlays.
3. If an alert opens, check the named output in the [output monitor](output-monitoring.md). Inspect the source, overlays, active scene and player. **已核对** dismisses the current incident for that output. Other alerts stay visible. After the sampled picture changes, a subsequent incident can warn again.
4. The session history and export include the output, incident number, condition, threshold and programme timestamps. They distinguish acknowledgement, content change, interrupted observation and a settings change. The alert itself never switches a scene, restarts an encoder, stops recording or reconnects a publisher.

## How the check works

The worker samples the centres of a 48 by 27 grid on each landscape frame and a 27 by 48 grid on portrait frames. It uses RGB before compression. Near-black means all three channels of every sampled point are at most 12 out of 255. Fluctuations below that limit do not restart the black timer. Otherwise the still check requires exact equality of every sampled RGB value across successive frames. A still-to-black transition starts a new interval.

The timer uses the 48 kHz programme clock. It runs independently of desktop polling and continues while the desk is detached. Standby suspends observation. The publisher check waits for a current sending connection for that canvas. An inactive recorder, a pause or a new recording epoch breaks the recording interval. The worker retains a small comparison grid for each running check. No image bytes enter alert events, exports or configuration.

A moving clock can hide a stalled camera. Open [input statistics](native-capture.md#check-an-input-under-the-overlays) to check the camera, display or window independently. The local **来源提醒** setting uses the current source reading and has no effect on the output alert settings or acknowledgements. Small details between grid points may be missed. An intentional black fade or an unchanged shot can trigger an alert. If the programme clock itself stops, the timer cannot advance. Check the transport and worker status separately. External compressed RTMP relay, preview-only sessions and remotely supervised workers do not expose this control.

## Reproduce locally

Run these commands from the workspace root. The two ignored tests require an isolated disposable profile in `LOCALAPPDATA` and `ORANGE_OUTPUT_TEST_HOME`, the packaged media worker in both `ORANGE_TEST_PROGRAM_WORKER` and `ORANGE_TEST_MEDIA_WORKER`, and a directory with FFmpeg and FFprobe in `FFMPEG_BIN`.

```powershell
cargo test --locked -p orange-program -p orange-media-worker -- video::watch:: native::picture::
cargo test --locked --bin orange-streaming -- picture_alerts_distinguish_both_canvases_and_the_clean_recorder room_picture_watch_resets_on_pause_and_emergency_cover --ignored --test-threads=1 --nocapture
```

The studio test publishes a green landscape overlay on black while keeping portrait and the clean recording black. It detaches the desk, acknowledges only the landscape alert, then cuts to blue. It compares the exported incident times against the cut and checks every decoded frame at 25 and 30 fps. The room test pauses and resumes recording while both senders stay active, then enables standby and checks the two completed files and alert history.
