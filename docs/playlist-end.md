# End a show after the final playlist item

Orange Streaming 0.2.116 lets a finite scene playlist close all streams and finish the local recording. For example, use a timed closing slide, or let a closing video play to its selected [out point](media-trim.md). The default behaviour keeps the last scene on air.

[Live duration adjustments](live-hold-timing.md) can move earlier takes. The confirmed final shutdown hold keeps its original duration. Changing an earlier hold shifts the start of the closing scene.

An [operator hold](operator-holds.md) can precede a timed closing scene. The worker waits for a separate release every round. With an operator hold on the last item you cannot arm playlist shutdown. A session timer still works.

The last item can start a [media fade](playlist-audio.md). If you enable automatic shutdown, allow enough time for the fade within the last hold. A fade does not delay the stop.

A [scheduled playlist start](timed-playlist.md) can be combined with a final stop. If the start is cancelled or missed, the final stop is cancelled as well. An independent session timer remains in effect.

## Set up the ending

If an ending follows a file, a [confirmed jump](live-media-cues.md) changes the remaining playback time. A prepared position has no effect until confirmed.

1. In the independent studio, choose local scenes and open **录制与推流 → 场景轮播**. In a [Windows room](room-playlists.md), open **直播中控 → 场景制作 → 场景轮播**. Choose a finite round count.
2. Select the final item's hold. **停留** runs from the end of the transition. **图层 #… 播完** follows a non-looping audio or video layer. Media advances during the transition. Confirm the selected layer, playback range and any media delay.
3. While recording or streaming, choose **核对轮播…**. Check **本次轮播末项播完后自动下播** and review the final condition, destinations and any linked cards or spoken lines. Click **确认轮播并自动下播**. The worker now owns the ending, including while the desktop is detached.
4. The active playlist summary displays **末项后自动下播**. Choose **取消自动下播** before the deadline to keep the room live. During earlier items the list continues. During the final hold this releases the playlist and leaves the current picture on air. If that hold was paused, the linked card and narration are retired as well.
5. Check **场次与录像** for the final reason and play back the sealed recording.

The choice is scoped to a single review of one session. Returning to the editor, starting another review, loading a preset or switching sessions cannot silently rearm it. The choice is absent from saved room playlists and exported presets. Continuous repeat has no last visit. Older workers do not offer this option. The [Windows operator guide](../packaging/windows/studio.md#轮播结束后自动下播) describes the controls in Chinese.

Choose **图片轮播 #… 播完** for a [slideshow ending](slideshow-automation.md). The image set must hold the last page or hide at the end. Changing pages can change the shutdown time. A set that starts paused waits for the presenter to resume it.

## Interaction with other controls

| Event | Result |
| --- | --- |
| Pause the playlist | A timed hold retains its remaining time. Media, timers and slideshows keep advancing unless paused separately. Resuming after a linked source has ended can stop the show immediately. |
| A linked narration is already playing | The natural ending waits until the line has finished. A delayed card can miss a short clip. Leave time for unrelated audio or manual announcements. |
| Fixed-duration final card | When automatic shutdown is selected, its display delay must be shorter than the timed hold. |
| Stop the playlist or enter standby | The planned playlist stop is cancelled. Returning from standby does not rearm it. |
| Invalid or looping end source, or preparation failure | The playlist stops and releases its automatic ending. A separate show timer can still take effect. |
| Manual stop or earlier session timer | That stop takes precedence, even if the playlist is paused. |
| Final hold reached in the background | The worker finishes the show without requiring a desktop connection. |

This option stops **all outputs for the current local show**. The independently configured session timer remains separate. Cancelling one does not cancel the other.

## Command and history

The optional `finish_after` field of the existing local `start_playlist` request must exactly match the final item's `hold`. It is valid only with positive `rounds`. For example, a playlist that should finish when layer 4 ends can include the following fields inside its playlist object, alongside the existing sequence and scene settings.

```json
{
  "rounds": 2,
  "finish_after": { "kind": "media_end", "layer": 4 }
}
```

The alternative hold is `{"kind":"seconds","seconds":10}`. Omit `finish_after` for the original keep-live behaviour. The live snapshot advertises support through `scene.playlist_finish`. Use `edit_playlist` with `operation: "keep_live"`, the run ID and current revision to disarm. This operation can release an ending for the same run even when a new item was prepared since the last snapshot. It cannot release the decision on another run.

A [playlist event](../crates/program/src/scene/playlist.rs) records the current ending condition. The [worker](../apps/media-worker/src/scenes/playlist.rs) enters `final_hold` only after the final transition has been published. It no longer prepares a successor. At the end boundary, `stopping` records the request to stop. The media worker stops acquiring new frames and [finishes pending AAC](../apps/media-worker/src/encode.rs) separately for the shared or private recording mix. AAC packets can include padding up to the end of the last 1,024-sample unit. For independent recording cuts and ordinary local shutdowns, see [audio at recording boundaries](recording-boundaries.md). The desktop checks the final `playlist_stop` journal reason for the exact room and session. A failed recording cannot be reported as a clean playlist ending.

## Reproduce the checks

Run `cargo test --workspace --locked` for timing, finite-list validation, invalidation, scene changes, narration, session checks and one-run consent. On Windows use a new disposable profile with FFmpeg and the packaged worker.

```powershell
$env:ORANGE_TEST_MEDIA_WORKER = (Resolve-Path -LiteralPath target/portable-0.2.182/orange-media-worker.exe).Path
$env:ORANGE_TEST_PROGRAM_WORKER = $env:ORANGE_TEST_MEDIA_WORKER
$env:ORANGE_OUTPUT_TEST_HOME = (New-Item -ItemType Directory -Path "target/interop/playlist-finish-$([guid]::NewGuid())").FullName
$env:FFMPEG_BIN = (Resolve-Path -LiteralPath target/interop/tools/ffmpeg/ffmpeg-9.0.2-essentials_build/bin).Path
cargo test --workspace --locked --bin orange-streaming -- production::tests::rotation:: production::tests::timed::detached_scene_seals_recording_and_both_outputs_without_a_desktop production::tests::timed::cancelling_the_live_countdown_keeps_recording_until_manual_stop --ignored --test-threads=1 --nocapture
node tools/test-support/scene-playlist.mjs $env:ORANGE_OUTPUT_TEST_HOME
```

The [ending exercise](../apps/desktop/src/production/tests/rotation/finish.rs) drives the review controls, tests cancellation, verifies timer precedence and decodes both loopback receivers and a recording. The media case plays 1.923 seconds from a 2.430-second WAV. The 25 fps case finishes while detached. The 30 fps cases reconnect the console, including a recording-only tone test. The [Node checker](../tools/test-support/scene-playlist.mjs) independently checks the original two-pass keep-live scenario. These are synthetic local checks, with physical hardware, real platforms and native Mac playback still pending.
