# Return to a chosen rundown segment

A live operator can take over a speaking presenter, prepare a different segment and give the selected segment the first words after the handoff. This works in the independent studio and Windows rooms with a local scripted presenter. A local question model, microphone and platform account are optional.

## During a show

1. With a speaking presenter on screen, press **F7** or click **真人接管**. Wait for **真人已接管**. The worker cancels temporary speech and parks the rundown. The existing microphone routing and mute settings stay in effect.
2. Expand **选择交还段落** and click **预备第 3 段** or the row for another segment. The title and number come from the frozen programme. A separate room opening, when present, counts as the first entry.
3. Check **交还目标**. Preparation runs in the media worker. You can keep speaking, change the selection or reopen the controls. If synthesis fails, select the same row to retry or choose another. The operator retains control.
4. When the prepared audio is ready, select **交还并从本段开头播出**. This deliberately clears a pause or hold and starts the selected segment at its beginning. The handoff time is the programme sample acknowledged by the encoder. The viewer may hear it later because of buffering.
5. To keep the original position instead, use **交还角色**. It discards the prepared choice and preserves a manual pause or hold. Pressing F7 again cannot return control to the presenter.

The selection affects this broadcast alone. Check that the presenter is visible and standby has been cleared. The new controls require a compatible worker. External relay, ordinary host-free shows and remote team scheduling do not expose this local operation. Team operators have [separate rundown controls](team-programme.md).

During rehearsal, use the [interruption timing panel](interruptions.md) to check how long it takes the role to stop. Taking over the presenter directly is an emergency cut. Its handoff receipt is separate from an ordinary interruption.

## What the worker checks

- The [shared selector](../apps/desktop/src/programme/handback.rs) sends the current handoff revision, rundown revision, segment index and an explicit preparation or playback request. The existing authenticated control connection also checks the session. An older worker cannot interpret the new command as an ordinary return.
- The [script player](../apps/media-worker/src/playout.rs) keeps at most one extra prepared segment alongside the current and next segments. A selection change releases unrelated audio and cancels obsolete synthesis. Preparing a target leaves the parked cursor untouched.
- The [handoff gate](../apps/media-worker/src/handoff.rs) keeps the audio clock out while the player validates readiness, starts a new visit at sample zero and releases the presenter. A stale selection, an unfinished takeover or a missing prepared clip cannot release the human presenter. A late encoder receipt for the previous visit cannot advance the new cursor.
- Session history records `return_selected` with the one-based segment number and cycle. The existing handoff event reports when the output changed. A selection by itself produces neither event.

## Local regression

Use an isolated Windows PowerShell session with a Mandarin system voice, FFmpeg and matching portable workers. The application uses native speech synthesis. FFmpeg is only the independent receiver and decoder in these tests.

```powershell
cargo test --locked -p orange-media-worker --bin orange-media-worker -- handoff:: playout::
cargo test --locked -p orange-streaming --bin orange-streaming -- handoff:: programme::handback::
$env:ORANGE_TEST_MEDIA_WORKER = (Resolve-Path target/portable-0.2.182/orange-media-worker.exe).Path
$env:FFMPEG_BIN = (Resolve-Path target/interop/tools/ffmpeg/ffmpeg-9.0.2-essentials_build/bin).Path
$env:ORANGE_OUTPUT_TEST_HOME = (New-Item -ItemType Directory -Path (Join-Path $env:TEMP ([guid]::NewGuid().ToString()))).FullName
$env:LOCALAPPDATA = $env:ORANGE_OUTPUT_TEST_HOME
cargo test --locked -p orange-streaming --bin orange-streaming -- studio_prepares_and_returns_to_a_selected_product windows_room_returns_to_a_prepared_segment --ignored --test-threads=1 --nocapture
```

The [studio test](../apps/desktop/src/production/tests/host/handback.rs) runs at 25 and 30 fps. It parks the first segment, skips the second and returns to the third. It compares the first sample of the selected speech with the encoded handoff time, decodes both local RTMP feeds and the recording, and checks for silence during takeover with no other audio inputs. The [Windows room test](../apps/desktop/src/relay/handoff.rs) reopens the controls before confirming a prepared segment. The tests use no live microphone or platform accounts.
