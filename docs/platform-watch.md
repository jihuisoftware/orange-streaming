# Watch platform broadcast status

Orange Streaming 0.2.178 can periodically check the status of a selected YouTube video or Twitch channel. The independent studio and local Windows rooms share the same controls. A presenter is optional. The feature uses the read-only session already opened by the comment collector.

## Start and stop

1. In **观众评论**, select the destination and connect its authorized comment source. Confirm the video ID or channel login. The associated output must have recent sending progress. A YouTube video whose owner has been verified can also be checked while its chat is waiting to open.
2. Choose **查询开播状态** for a single check. For repeated checks choose **1 分钟**, **3 分钟** or **5 分钟**, then **开始巡检**. The first lookup starts when the cooldown allows. Each target requires its own opt-in. Queries consume provider quota.
3. Switch tabs or collapse the inbox. The summary keeps the target number and platform visible. A change from live to inactive or upcoming prompts a playback check. **知道了** dismisses a notice. It has no effect on media or polling.
4. Expand **最近巡检状态变化** on the chosen target to see the latest eight changes. Identical successive results share one entry. The time beside an entry refers to the change. The latest result is current for 60 seconds. With longer intervals the desk may show no recent result between checks.
5. Click **停止巡检** in the summary or **关闭自动巡检** in the comment panel to stop. The chat stays connected. Start a new watch after changing the output connection, reconnecting the collector or returning to a show from the background.

## What the operator should check

| Observation | Desk response |
| --- | --- |
| Live | Check that the specified channel is actually showing this production and that the audio is correct. |
| Upcoming or inactive | The desk can keep watching. A change away from live appears outside the inbox. |
| Ended | The watch stops and displays a notice. The local encoder and recording continue. |
| Timeout or unavailable | The platform state is unknown. Automatic retries use twice the selected interval after the first failure and progressively longer waits up to 15 minutes. |
| Rate limited | The later of the scheduled check and the provider's retry deadline applies. Manual checks observe the cooldown too. |
| Authorization rejected or channel mismatch | Automatic checking stops. Check the selected account and channel before connecting again. |

A lookup cannot open or close a broadcast, register playback, change an output route or modify a comment. A live channel can be displaying another programme. Check the actual player and record the result using the normal [viewing controls](studio-output.md#查询平台开播状态).

## Scheduling and privacy

The [scheduler](../apps/desktop/src/production/chat/status/watch.rs) uses a monotonic clock. The interval starts at response time. Manual requests share the same cooldown and reset the next automatic deadline on completion. At most one request can be pending for a target. A late desktop tick does not replay missed intervals. The existing [query task](../apps/desktop/src/production/chat/status.rs) enforces a 10-second timeout and keeps authentication material out of the UI messages.

Stopping, losing sending progress or changing connections cancels the pending result. A retry deadline already returned by the service survives cancellation on the same collector. A comment interruption, authorization loss or disabled target also stops the watch. Connection-specific history stays in memory. The watch and its interval are never saved with the room. See [Windows room comments](room-comments.md) and [platform setup](../packaging/windows/platforms.md).

## Local regression

In a dedicated PowerShell session, use the matching Windows portable build and FFmpeg. The minute-long test uses two loopback receivers, an MP4 and local HTTP and WebSocket fixtures. It uses no real account or public channel.

```powershell
cargo test --locked -p orange-streaming --bin orange-streaming -- production::chat::status:: production::chat::tests::contract:: production::chat::twitch::tests::
$env:FFMPEG_BIN = (Resolve-Path target/interop/tools/ffmpeg/ffmpeg-9.0.2-essentials_build/bin).Path
$env:ORANGE_TEST_PROGRAM_WORKER = (Resolve-Path target/portable-0.2.182/orange-media-worker.exe).Path
$env:ORANGE_TEST_MEDIA_WORKER = $env:ORANGE_TEST_PROGRAM_WORKER
$env:ORANGE_OUTPUT_TEST_HOME = (New-Item -ItemType Directory -Path (Join-Path $env:TEMP ([guid]::NewGuid().ToString()))).FullName
$env:LOCALAPPDATA = $env:ORANGE_OUTPUT_TEST_HOME
cargo test --locked -p orange-streaming --bin orange-streaming -- automatic_broadcast_checks_stay_scoped_during_a_live_recording refresh_limit_cursor_loss_and_revocation --ignored --test-threads=1 --nocapture
```

The [desktop exercise](../apps/desktop/src/production/chat/tests/studio/watch.rs) clicks the two opt-ins, collapses the inbox, changes the fixture states and waits a real minute. It checks request counts, chat progress, connection identity, recording continuity, video packet timestamps and an empty playback log. The [deterministic tests](../apps/desktop/src/production/chat/status/watch/tests.rs) cover cancellation, authorization, rate limits, expiry and reconnects on both destination naming schemes. Real channel and viewer verification remain pending.
