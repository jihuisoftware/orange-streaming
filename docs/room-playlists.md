# Automated scene playlists in Windows rooms

From Orange Streaming 0.2.161 a Windows room can run up to 32 scene entries, including repeats. The media worker prepares one successor at a time. A local recording is enough to rehearse. Neither a viewer account nor a model is needed. This feature applies to **直播中控 → 场景制作**. Full-screen actor broadcasts, external RTMP relays and supervised team jobs keep their existing controls.

For a [single scheduled take](room-switching.md), stop the playlist before preloading another scene. The operator can check the most recent playlist step in the room overview.

For a short overrun or an early finish, [adjust the current fixed hold](live-hold-timing.md) in the live panel. The next round follows the saved plan.

For a live demonstration or an open-ended discussion, use an [operator hold](operator-holds.md). The overview shows when the show needs a decision. Reopen the room and confirm the next take when ready.

## Run a local rehearsal

1. Prepare at least two scenes with clearly different backgrounds. Save changes and review both canvas layouts. If the scenes contain a presenter, reserve that exact actor for the show. Check all device bindings before confirmation. The next scene can open a capture source before it goes on air.
2. Expand **场景轮播**. Use **按场景顺序填入** for an empty list, or **添加当前预览** for individual entries. Pick the incoming transition, a hold and the number of rounds. A fixed hold starts when the transition completes. Media end, countdown and slideshow holds follow the selected layer.
3. Choose **保存本房间轮播**. Before output starts you can also export or load an `.orange-playlist` file. Reopening a room, importing or restoring a backup never starts a broadcast.
4. Start a local recording with no destinations. Choose **核对轮播…**. The review shows the upcoming scenes, transitions, holds and any linked cards. Confirm when ready. By default the first item takes when prepared. Select [定时开始轮播](timed-playlist.md) before review to hold the current programme until an announced time.
5. Try **暂停轮播** and **继续轮播**. A paused fixed hold retains its remaining time. The current video, recording and layer clocks continue. **提前切入下一项** advances once when the next item is ready. **停止轮播** releases the switcher after any in-progress transition. The programme stays live and a manual take is available again.
6. By default the last scene stays on air. To [end the entire session](playlist-end.md), choose **本次轮播末项播完后自动下播** in a finite review. **确认轮播并自动下播** authorizes the worker to stop every output after the final hold. **取消自动下播** revokes that permission for this run. A separate session timer can still end the show earlier.

## Cards, speech and sound

- [Prepare a deck](card-decks.md) and save it in the room. Link cards to entries, set their delays and inspect every selected text. Display approval and [narration approval](scene-narration.md) are separate. An ordinary scene can use the local Chinese system voice. A reserved speaking presenter uses its configured voice on eligible scenes.
- Per-entry [media fades](playlist-audio.md) affect the selected stream, recording or monitor lanes. A manual adjustment takes priority for that lane.
- **A confirmed Windows playlist continues when the desk closes.** This includes its linked cards, authorized readings and any confirmed final stop. To cancel those actions, stop the playlist before leaving. An individually pinned [manual card or poll](room-graphics.md) expires without a controller. In the independent studio, background handoff clears scene cards and narration while the playlist can continue.
- Use the room desk to rejoin the session. The live status and controls follow the worker's run. Changes in the editor only affect later confirmations. Entering standby cancels rotation. Returning to the primary scene does not rearm it.

## Storage and recovery

The [Windows room store](../apps/desktop/src/room/playlists.rs) keeps a separate revision per room. Saves and clears check it under a SQLite write transaction. The [review panel](../apps/desktop/src/relay/playlist.rs) also checks the saved version and referenced scene and card contents before sending the expanded list to the authenticated worker. A stale step command cannot advance a later item. Stop and cancellation of automatic shutdown cover the current run, even through a transition. Neither command applies to a different run.

The portable list contains references, timing, transitions and optional media changes. Device choices, runtime approvals, destinations and card text stay out of the list. A [room handoff](scene-studio.md) can include a matching saved list. For linked cards explicitly include the saved deck and the list. That deck contains the full text. A mismatched list is omitted from the handoff. A profile backup preserves well-formed stale settings and flags mismatches in the restore inventory.

## Reproduce the Windows checks

Use a fresh PowerShell session with FFmpeg available at the example path or adjust the path. The second worker test uses an installed Mandarin voice. The first needs only local recording and two loopback RTMP receivers.

```powershell
cargo test --locked --workspace -q -- room_playlist production::playlist:: scenes::playlist::
cargo xtask package-portable
$env:FFMPEG_BIN = (Resolve-Path target/interop/tools/ffmpeg/ffmpeg-9.0.2-essentials_build/bin).Path
$env:ORANGE_TEST_MEDIA_WORKER = (Resolve-Path target/portable-0.2.182/orange-media-worker.exe).Path
$prior = $env:LOCALAPPDATA
try {
    foreach ($test in 'windows_room_playlist_handoff_and_autonomous_finish', 'windows_room_playlist_reads_only_the_approved_cards') {
        $dir = Join-Path $env:TEMP ([guid]::NewGuid().ToString())
        $env:ORANGE_OUTPUT_TEST_HOME = (New-Item -ItemType Directory -Path $dir).FullName
        $env:LOCALAPPDATA = $env:ORANGE_OUTPUT_TEST_HOME
        cargo test --locked --workspace --bin orange-streaming -q -- $test --ignored --test-threads=1 --nocapture
        if ($LASTEXITCODE) { throw "Failed $test" }
    }
} finally {
    $env:LOCALAPPDATA = $prior
}
```

The [operator tests](../apps/desktop/src/relay/playlist/tests.rs) use pointer events, the packaged worker and real local recordings. They check both layouts, pause and reattachment, stale commands, manual takeover, a 32-entry run, final timing, graphics, audio and the session archive. The background checks drop the operator panel before the worker completes the run. Public viewing, physical devices and native macOS operation remain separate trials.

[Development results](progress.md) · [Windows operator guide](../packaging/windows/studio.md)
