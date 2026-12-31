# Show an announcement for the winning choice

Link poll choices to cards saved in the current room. A vote can suggest an operator-written message, such as a pet introduction or a product note. Only a separate confirmation sends it to the programme. No model, avatar, camera or external chat account is required for rehearsal.

For an individual viewer request without a vote, try [preapproved keyword replies](keyword-replies.md) with the same saved cards.

## Try the Pet Street pair

Use a spare room in the independent studio or the Windows room desk. Saving the example replaces the room's current deck. Export any cards you want to keep first.

1. In **信息卡编排**, select **宠物街回应卡示例**, inspect the four messages, then **确认载入卡组** and **保存本房间卡组**. The same [card file](../assets/templates/PetStreetAnswers.orange-cards) can be imported manually.
2. Start a local recording without streaming destinations. In **观众投票 → 从题单选题…**, select **宠物街回应题单示例**. Check the two questions and eight card references, then choose **确认追加题单**. Alternatively open the [matching collection](../assets/templates/PetStreetAnswers.orange-polls).
3. Select **下一站去看谁？** and choose **填入本轮草稿**. Review the choices and links. Select **预览投票** and **确认上屏并开始投票**.
4. Click **模拟投 2** and **模拟投 4**, then **提前结束投票**. The dog and parrot are tied. Select **预览并列加赛** and **确认上屏并开始加赛**. The dog is now number 1. Select **模拟投 1** and close the runoff.
5. Choose **预览领先信息卡**. Check the fixed title **豆豆** and the leftward message about the red ball on both layouts. **返回票数** closes the review without publishing. Open it again and choose **确认领先信息卡上屏**. The message runs for eight seconds.
6. Choose **结束本轮并返回编辑**. The announcement finishes on its own. To end it early choose **立即撤下** in **直播信息卡**.

This example uses scripted introductions. It does not contact the Pet Street app. Use [audience polls](audience-polls.md) for connected YouTube or Twitch chats and their vote eligibility rules.

## Build your own

- Save the [card deck](card-decks.md) first. In the question editor expand **关联信息卡（可选）**. Choose cards individually or use **按卡组顺序关联**. The order button replaces existing card assignments and leaves excess choices unlinked. Change a choice label to clear that choice's links. Scene and announcement links can coexist.
- Add the question to a [collection](poll-collections.md) and save it before closing the room. Share the deck separately. A collection stores a SHA-256 fingerprint of the saved card content. It excludes the card body, viewer information, approval and voice settings. The fingerprint is a matching aid. Do not treat it as a secret.
- Reordering a deck preserves links. The title, text, style, position, duration and scrolling direction must still match. For missing or changed cards restore the matching deck or load only the question text and relink. Unsaved edits do not replace the saved version. A studio attached to a background session leaves this local library unavailable.
- A closed round needs one positive leader. A tie, no votes or an unlinked winner leaves the ordinary results controls available. A runoff follows the original option through any renumbering. Changing the session, source connection, tally, card or programme during review requires a new check.
- Confirming replaces the current graphic on all programme outputs. It leaves the scene unchanged. Publishing totals and taking a linked scene have separate controls. The announcement is silent unless you approve [local narration](card-narration.md) during this review. A [clean recording](clean-recording.md) omits its picture and follows the recording mix for sound.

## Local checks

Use the matching packaged worker, FFmpeg and a fresh isolated profile from [audience polls](audience-polls.md). The room exercise needs Windows. The dual-chat test feeds simulated events to two local receivers and checks decoded output.

```sh
cargo test --workspace --locked -- poll_book poll_followup
cargo test --workspace --locked --bin orange-streaming -- --ignored --test-threads=1 --nocapture room_poll_followup_rehearses dual_chat_moderated_poll_and_confirmed_results_reach_both_layouts
```
