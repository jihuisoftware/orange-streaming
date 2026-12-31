# Restart one live output

Use this control in the independent studio or a local Windows room when a particular player is stuck even though the sender still reports an established stream. Check the source, the mixer and the player first. Reconnecting cannot fix a muted mix or an upstream feed that has stopped producing keyframes.

**The selected destination will lose its current connection.** A platform can end the event or require a new broadcast. The other outputs and local recording continue. The control uses the existing destination configuration and does not change platform settings.

## Choose the right action

| State | Operator action |
| --- | --- |
| Established, including a stale media progress indicator | Choose **重连目标 …**, verify the destination and connection number, then confirm within ten seconds. Cancel with **取消重连** or Esc. |
| Waiting between failed attempts | Choose **立即重试** to skip the remaining wait once, or wait for automatic recovery. |
| Intentionally disabled | Use the existing enable or staged publication controls. Reconnect cannot enable an output. |
| Waiting for the first keyframe | Check the source. A reconnect offer appears only after media has been sent. |

After reconnection, inspect the destination's platform player again and register a fresh [viewing observation](studio-output.md#重连后核对观看结果). The previous check belongs to the previous connection. A new local write cannot prove remote playback.

## What happens on the wire

The [sender](../apps/media-worker/src/output.rs) exposes a [single-use request](../apps/media-worker/src/output/reconnect.rs) for an established connection. The local control channel checks the session and destination. A click for an old connection cannot interrupt its successor, affect another route or shorten a pending retry. The [confirmation](../apps/desktop/src/production/dashboard/reconnect.rs) expires with the connection, a stale status snapshot or a change of session.

For an external source, each new connection can retain a [short opening](relay-start.md) beginning at a keyframe received during that attempt. It never reuses the previous connection's pending pictures.

The same sender task drops its current socket before opening another. It discards the old queue and starts a new RTMP or RTMPS session with the same URL, stream key, certificate checks and canvas. It sends fresh headers and starts on a keyframe. For an external relay the original upstream publisher stays connected. A failed replacement goes through normal automatic backoff. [Scheduled team broadcasts](team-retry.md) retain their separate lease and retry controls.

The [interruption history](../crates/sessions/src/timeline.rs) records the original connection number, time to the first new media write, connection setup time and keyframe wait. The operator action does not count as a failed attempt. Actual failures during recovery still count. Exports use destination aliases.

## Local checks

Run from a dedicated PowerShell session with the matching Windows portable build, FFmpeg and FFprobe.

```powershell
cargo test --locked --workspace -- reconnect:: timeline::
$env:FFMPEG_BIN = (Resolve-Path target/interop/tools/ffmpeg/ffmpeg-9.0.2-essentials_build/bin).Path
$env:ORANGE_TEST_MEDIA_WORKER = (Resolve-Path target/portable-0.2.182/orange-media-worker.exe).Path
$env:ORANGE_OUTPUT_TEST_HOME = (New-Item -ItemType Directory -Path (Join-Path $env:TEMP ([guid]::NewGuid().ToString()))).FullName
$env:LOCALAPPDATA = $env:ORANGE_OUTPUT_TEST_HOME
cargo test --locked --workspace --bin orange-streaming -- restart_one_live_publisher_without_restarting_the_studio_or_relay room_reconnect_recovers_decodable_video_after_the_listener_returns --ignored --test-threads=1 --nocapture
```

The [studio test](../apps/desktop/src/production/tests/deferred/reconnect.rs) uses four local media workers. It restarts the portrait connection, then independently restarts a relay of the uninterrupted landscape feed. It checks the recording runs, old and new observations, connection lifetimes, audio peaks and first keyframes at 25 and 30 fps.

The [Windows room test](../apps/desktop/src/relay/live_tests/reconnect.rs) deliberately leaves the second receiver offline until the publisher enters retry. It measures from launching the replacement FFmpeg listener to receiving a decoded green frame. The two timing measures describe different events. Neither is a measurement of platform latency, production network recovery or physical failover.
