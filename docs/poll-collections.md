# Prepare an audience poll collection

Prepare up to 24 questions for a programme before recording or publishing. Each entry holds one question, two to four choices, a voting duration and optional links to saved scenes and [winner announcements](poll-followups.md). The collection belongs to the local editor. Save a file if you want to reuse it after closing the room.

## Rehearse a Pet Street show

1. In the independent studio, [create a copy of 宠物街 · 午后散步](starter-rooms.md). Keep the original scenes for this exercise. Open **录制与推流**, choose a local recording directory and leave all streaming destinations empty. In a classic Windows room, choose scene production in the live control desk.
2. Expand **投票题单**, then choose **宠物街题单示例**. Review the three questions and their seven scene references. Choose **确认追加题单**. This adds the entries to the list without changing the current preview or starting the programme. You can also open [PetStreet.orange-polls](../assets/templates/PetStreet.orange-polls).
3. Select the second question and use **题目下移**. The question about the last stop now comes second. Return to the first question and choose **另存题单…**. Use a new filename. Existing files are never overwritten.
4. Start a local recording. Open **观众投票 → 从题单选题…**. Select the first question, then choose **填入本轮草稿**. Verify the question, choices, duration and scene links. Use **预览投票** and **确认上屏并开始投票**. Nothing is shown to viewers until that confirmation.
5. Click **模拟投 2**, **提前结束投票**, then **预览领先场景**. The dog is now the preview. The programme still shows the original cat scene. Review the picture and sound before any separate take. For this exercise, leave the programme unchanged.
6. Choose **结束本轮并返回编辑**, then **从题单选题… → 下一题 → 填入本轮草稿**. Confirm the new poll separately. Vote for option 3, close early and preview the parrot. Preview and confirm the result. Only the second round's vote should appear.

A show with streaming destinations uses the connected chats and the [normal moderation and eligibility rules](audience-polls.md). Loading a question leaves the current chat selections alone. Confirm the selected chats before displaying a poll. An active poll, a runoff and a result review keep their original question. End the current round to select another one.

## Edit and exchange questions

- In **编辑区**, enter a question of up to 16 characters, distinct choices of up to six characters each and 10–120 seconds. Use **关联预览场景（可选）** to choose previews. Click **加入题单** to append the draft. Only entries in the collection are saved.
- To revise an entry, select it and click **填入编辑区**. Edit the fields, then **替换所选题目…**. Check both versions before confirming. Selecting another row or moving it does not replace the draft. Removing a question also requires confirmation.
- During a show, you can add a manually drafted question from **从题单选题…** before starting its review. **返回投票草稿** returns without replacing the form. No entry starts automatically.
- **打开题单…** reads a UTF-8 JSON file with the extension `.orange-polls` and a maximum size of 64 KiB. Review it before appending. Cancel if the contents are unexpected. An invalid or oversized collection cannot partially update the list.
- A scene reference contains the saved scene ID and a digest of its serialized content. The receiving room must have the same scene. Missing or modified scenes disable linked loading. **仅追加题目** drops every imported link. **仅填入文字和时长** loads one question without its links. You can relink it in the editor.

- An optional `card_sha256` identifies a card by its full saved content. The receiving room needs a matching saved deck. Check both link types before appending a collection. The text-only actions remove both kinds. Older strict readers reject entries containing the new field.

Treat question and choice text as public copy. The file omits devices, channels, accounts, votes and connection details. Importing or selecting a question never starts a capture. Manually previewing a winner can use devices already bound on the receiving computer. A collection file is independent of scene and room backups.

## Regression checks

Run `cargo test --locked --workspace --bin orange-streaming -- poll_book`. With the isolated worker and recording directory described in [audience polls](audience-polls.md), run `cargo test --locked --workspace --bin orange-streaming -- prepared_poll_collection_drives_two_reviewed_rounds --ignored --nocapture --test-threads=1`. The rehearsal uses simulated votes and no real chat account.

Use a fresh profile for each Pet Street test because the fixture creates a named room. To independently check the reordered file and the recorded graphics, run `node tools/test-support/poll-collection.mjs <poll-collection-directory> <first> <second> <result>` with FFmpeg available. Substitute the three integers from `starts_48k` in the test output. The checker expects the two questions below the centre line and the approved result above it.
