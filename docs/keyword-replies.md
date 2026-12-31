# Respond to exact chat keywords

Use **关键词回应** to let viewers request a fixed message from a saved card deck. For example, a viewer can type **豆豆** to see the dog's introduction. An operator reviews every public response before enabling the feature for the current scene. While enabled, a matching message needs no further click. The desk never sends a chat message, starts speech, selects a scene or calls a model.

## Rehearse with Pet Street

1. Use a spare room in the independent studio or a Windows local scene room. In **信息卡编排**, load **宠物街回应卡示例**, confirm and choose **保存本房间卡组**. Export any previous list before replacing it. The same [example deck](../assets/templates/PetStreetAnswers.orange-cards) is available as a file.
2. Start a local recording with no streaming destinations. Leave scene playlists, polls and card rotation off. Open **关键词回应** and choose **橘子** and **豆豆**. Check the interval, maximum submissions and time limit.
3. Choose **核对关键词回应…**. Review both canvases on every page with **下一条回应**. Check the actual body and scrolling direction. The public heading will be **模拟回复**. Choose **确认本场自动显示已核对回复**. There is no trigger on activation.
4. Choose **模拟关键词 · 豆豆**. The message enters the normal rehearsal inbox. The dog introduction scrolls left. Use **撤回全部模拟评论** in the rehearsal controls to withdraw the source. To try another message after the interval, switch to another simulated viewer first.
5. Choose **停止关键词回应** to stop accepting triggers and withdraw the current automatic reply. Check the picture before closing the room. Ending rehearsal cannot erase recorded frames.

## Use during a show

- Connect the [YouTube or Twitch inbox](room-comments.md) for each desired destination. Check the specific chat rooms, then select sources under **关键词回应**. A reserved but inactive destination cannot provide rehearsal messages. The selected inputs control eligibility. A reply appears across all ordinary programme layouts, including local recordings and other destinations. [Clean recording](clean-recording.md) omits the graphic.
- The saved card title is the keyword. It must contain a letter or Chinese character. The entire message must match after trimming surrounding whitespace. English letters ignore case. Additional punctuation or words prevent a match. Duplicate selected keywords are rejected. Use a duration of 3–30 seconds. The fixed heading is **主播回复**. Only the reviewed body, colour, placement, duration and optional direction are copied from the card.
- The default interval is 15 seconds, with ten submission attempts in ten minutes. Choose 5–300 seconds, 1–100 attempts and 1–60 minutes. One account can trigger once per selected destination per activation. The interval starts on submission. The controls show the remaining interval. A failed submission or a missing confirmation after four seconds stops automatic replies. The final submitted reply may finish within the time limit.
- The desk keeps the approved copy until you stop it. Editing the saved deck does not change a running response. Stop and review again to update it. Closing the setup section does not pause an active session. Changing scenes, standby, source loss, collector retry, controller handoff or a new scene playlist ends the authorization.
- Ordinary deduplication, [local mutes](viewer-mutes.md), [held comments](comment-hold.md) and the per-account pace filter apply first. Old rows, ballots and released backlog do not start a reply. New messages need a provider timestamp inside the current window and no more than 15 seconds old. Check the computer clock. The desk considers at most one match per processing cycle and drops competing matches. It does not build a delayed reply queue.
- Automatic replies cannot replace a graphic or interrupt a scene playlist. A manual replacement takes priority. **立即撤下** removes the current graphic. Use **停止关键词回应** to end the whole authorization. Deletion, ban, local mute, source loss or a missing controller lease can remove a visible reply early. Look for **已回复上屏** after the worker reports a start sample.
- Session history identifies keyword replies by origin, direction and action. The keyword mapping, viewer identifier, input message and approved response text stay out of the event. The deck and video may contain public copy. Share them accordingly. The feature starts disabled in each session and works only with a matching worker.

## Local checks

Use a fresh profile, FFmpeg and the matching worker as described in [live cards](live-cards.md). The Windows room exercise clicks the recording-only controls. The dual receiver exercise uses synthetic comments and local RTMP listeners.

```sh
cargo test --workspace --locked -- keyword_
cargo test --workspace --locked --bin orange-streaming -- --ignored --nocapture --test-threads=1 keyword_deletion_and_feed_loss room_keyword_replies_require
```
