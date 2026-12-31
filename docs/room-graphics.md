# Cards and audience polls in Windows scene rooms

Orange Streaming 0.2.159 adds two controls to **直播中控** during a local scene recording or stream. **直播信息卡** displays approved text. **观众投票** lets an operator ask a question and decide whether to show the result. A presenter, a model and a microphone are optional. A full-screen actor source, the standalone test signal, an external RTMP relay and a supervised team worker do not use this room overlay path.

## Rehearse without a channel

1. Start a scene recording with no destinations. Use the regular programme recording to review the text. A clean recording omits these overlays.
2. Choose **编辑上屏文字…**. Write an announcement or fill it from an approved product or knowledge entry. For a scene without a presenter the desk takes a copy of the local catalogue on attachment. With a presenter, the catalogue must match the digest that the worker received at launch.
3. Choose **预览横竖屏** and check the line breaks in both layouts. Confirm to put the text on the programme. **立即撤下** removes the current display. The desk can keep an untimed card visible while you work.
4. Expand **观众投票**. Select **宠物街示例** and optionally [associate saved scenes](audience-polls.md) with the choices. Check both previews and confirm the question. Use the simulation buttons, then close voting early. The graphic and history identify a simulated poll. Configuring a stream destination disables simulation.
5. For a single leading choice, **预览领先场景** opens the associated saved scene locally. Check its device bindings first. The action leaves the live scene and any scheduled transitions alone. Review and confirm the results separately. A tie, an empty tally or a changed scene requires manual scene selection.

For [scheduled scene cards](room-playlists.md), use the scene playlist. That separate approval lets the room continue the selected graphics after the desk closes. The renewal rules below apply to manual displays and polls.

For [a single scrolling notice, question or reply](live-ticker.md), choose the direction in the live editor. The title stays fixed and the body makes one pass. The ordinary room display lease still applies.

## Rotate prepared cards

From 0.2.160, choose **直播中控 → 场景制作** and open **信息卡编排** before or during a show. Write an announcement, copy facts from an approved product or import the [Pet Street example](../assets/templates/PetStreet.orange-cards). Review it and save it to the room. A deck holds up to 12 timed cards. Choose one card or check every page before starting the rotation. [Card decks](card-decks.md) covers timing, gaps and repeats.

Mix **信息卡**, **向左滚动** and **向右滚动** in one list. Review the title and the moving line on both layouts. You can also save a moving card and select it on a scene playlist item.

For [spoken announcements](card-narration.md) leave the presenter off and approve each timed body in the review. The room renews the visual and voice together. Removing the card stops its voice.

- The active list is a snapshot. Saving a new draft or clearing the saved list leaves the current display running. **立即撤下** removes it. Confirming a separate question, poll or result replaces it.
- **暂停信息卡** stops the card timer while the programme continues. A moving card freezes in place. A still card stays fully visible even if paused during a fade. Pausing during a gap keeps the screen clear. Resume or advance from the desk that started the rotation. Returning to a room does not restart a list.
- Profile backups contain saved text. The export window offers the saved version when you explicitly opt in. The independent studio can import the resulting room package. A single scene file and the default room export omit the deck.

## Reply to a comment on screen

Select **回复上屏** to start with an empty reply and keep the message private. A room without a presenter can still use approved local product facts. Review the two layouts before confirming. The [reply workflow](live-cards.md#reply-on-screen-without-speech) also works in a recording-only rehearsal.

For prewritten introductions try [keyword replies](keyword-replies.md). Check the exact source, both layouts for each body, interval and submission limit before enabling. The stop button also withdraws the current keyword reply.

## Use an authorized chat

Follow [Room comments](room-comments.md) to verify the video or channel for each target. The operator can edit a comment before displaying it. The editor omits the nickname, but the message itself may include private details. Check the wording before confirmation. Removing a comment, banning its author or losing the original connection withdraws the pinned question.

Choose which connected feeds count toward a poll. Each account contributes its first valid single-digit vote per source. Deletions and bans can change the total before counting closes. The desk waits five seconds after voting ends for messages sent before the cutoff. Losing an included feed cancels the open round. Question and result graphics appear on all programme destinations, including destinations excluded from counting. No chat message is sent back.

After a tie use [a runoff](audience-polls.md#break-a-tie-or-repeat-a-question) to present just the leaders. A repeat restarts all current choices. Both require a new two-layout review and retain the same chat sources. Check the new numbers and ask viewers to vote again.

In **关联信息卡（可选）**, assign a saved announcement to a choice. A unique leader allows a [separate card review](poll-followups.md). A runoff keeps the original card despite changes to choice numbers.

## Recovery and privacy

- The [room controller](../apps/desktop/src/relay/comments/graphics.rs) sends session-bound display actions on an ordered queue separate from answer approval. The [media worker](../apps/media-worker/src/cards.rs) checks the scene, standby state, card revision and freshness of the preview. A room resolves slot 2 to `output-2`. The independent studio uses `target-2`. A moderated display requires the original live connection.
- Only an acknowledged display can be renewed by its controller. The moderation path decides whether a pinned comment or an open poll can continue. Replayed timestamps cannot extend the deadline. Closing the desk requests removal of its last display. After three seconds without renewal the worker removes the display on the next rendered frame, even for a manual hold or published results. Reattaching cannot resume a poll or take over a previous controller's renewal.
- [Live cards](live-cards.md) and [poll results](audience-polls.md) share one programme overlay. Entering standby clears the display. The room history stores actions and aggregate counts. Recordings and viewer copies may retain anything shown on air. Review those files before sharing.

## Local regression

Use PowerShell on Windows x64 with FFmpeg installed at the example path or adjust the path. Run in a fresh test profile. The [tests](../apps/desktop/src/relay/comments/tests/live/graphics.rs) click the actual desk controls and drive a packaged worker. One records a rehearsal and interrupts renewals. A second injects synthetic YouTube and Twitch events into the two feed receivers, records MP4 and receives two loopback RTMP outputs. The [deck test](../apps/desktop/src/relay/comments/tests/live/graphics/rotation.rs) drives a saved two-card list on a recording and both receiver layouts, checks the three gaps and the 15-second endpoint, then pauses, resumes, advances and clears a second run before confirming one card. The tests decode the outputs and check visibility, removal, session history and unchanged programme selection. They do not sign in or check playback on a public service.

```powershell
cargo test --locked --workspace -q -- room_card_decks cards::rotation
cargo xtask package-portable
$env:FFMPEG_BIN = (Resolve-Path target/interop/tools/ffmpeg/ffmpeg-9.0.2-essentials_build/bin).Path
$env:ORANGE_TEST_MEDIA_WORKER = (Resolve-Path target/portable-0.2.188/orange-media-worker.exe).Path
$prior = $env:LOCALAPPDATA
try {
    $root = Join-Path $env:TEMP ([guid]::NewGuid().ToString())
    $env:ORANGE_OUTPUT_TEST_HOME = (New-Item -ItemType Directory -Path $root).FullName
    $env:LOCALAPPDATA = $env:ORANGE_OUTPUT_TEST_HOME
    cargo test --locked --workspace --bin orange-streaming -q -- room_graphics_ room_visual_reply_ room_rehearsal_publishes_reviewed_facts_ --ignored --test-threads=1 --nocapture
    if ($LASTEXITCODE) { throw 'Room graphics checks failed' }
} finally {
    $env:LOCALAPPDATA = $prior
}
```

[Windows operator guide](../packaging/windows/studio.md#观众投票) · [Development results](progress.md)
