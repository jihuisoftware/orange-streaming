# Respond to exact chat keywords

Use **关键词回应** to let viewers request a fixed message from a saved card deck. A single response can have up to six exact triggers including the saved title. For example, a viewer can type **豆豆** to see the dog's introduction. An operator reviews every public response before enabling the feature for the current scene. While enabled, a matching message needs no further click. The desk never sends a chat message, starts speech, selects a scene or calls a model.

## Rehearse with Pet Street

1. Use a spare room in the independent studio or a Windows local scene room. In **信息卡编排**, load **宠物街回应卡示例**, confirm and choose **保存本房间卡组**. Export any previous list before replacing it. The same [example deck](../assets/templates/PetStreetAnswers.orange-cards) is available as a file.
2. Start a local recording with no streaming destinations. Leave scene playlists, polls and card rotation off. Open **关键词回应** and choose **橘子** and **豆豆**. Check the interval, maximum submissions and time limit.
3. Choose **核对关键词回应…**. Review both canvases on every page with **下一条回应**. Check the actual body and scrolling direction. The public heading will be **模拟回复**. Choose **确认本场自动显示已核对回复**. There is no trigger on activation.
4. Choose **模拟关键词 · 豆豆**. The message enters the normal rehearsal inbox. The dog introduction scrolls left. Use **撤回全部模拟评论** in the rehearsal controls to withdraw the source. To try another message after the interval, switch to another simulated viewer first.
5. Choose **停止关键词回应** to stop accepting triggers and withdraw the current automatic reply. Check the picture before closing the room. Ending rehearsal cannot erase recorded frames.

## Add more ways to request a card

After selecting a card, open **其他触发词**. Enter one phrase per line, up to five more per card. Each phrase must be 1–16 characters long and contain a letter or Chinese character. Blank lines are ignored. Use **只用卡片标题** to remove the extra phrases. Deselecting a card also clears its extra phrases and action.

Open **试配一句评论** and try a complete message before enabling replies. This local check only compares words. It does not create an inbox item, run a gesture, change the quota or start a reply. For example, with the sample loaded, ` Orange ` selects 橘子. `Orange!` does not. English case and surrounding spaces are ignored. Punctuation and internal spaces matter. A phrase cannot duplicate any other selected title or phrase, including on its own card.

Review the full list of phrases on each response page along with the approved reply and optional action. All phrases for a card use the same public text and action. They share the normal rate limits. A viewer cannot bypass the per-account allowance by using another phrase or another card. The comment still goes through moderation. Removing the matching message withdraws the linked reply.

## Reuse a trigger list

1. Save **宠物街回应卡示例** as the room deck, choose **宠物街触发词示例** and inspect the four groups. For a saved file choose **载入触发词表…** and select a [sample trigger list](../assets/templates/PetStreet.orange-keywords) or your own `.orange-keywords` file.
2. Click **确认载入触发词表** to replace the current selection and phrases. This also clears the selected live sources and presenter actions. The local limits are retained. Rehearsal uses its one simulated source. To keep your setup unchanged, use **取消载入触发词表**.
3. Select live sources and actions again if needed. Review every page and approve the responses for this show. In a recording-only rehearsal, try **模拟关键词 · 桔子** or **模拟关键词 · 小橘**. Either selects the 橘子 card. Switch simulated viewers and wait for the cooldown between attempts.
4. To reuse your edits, choose **另存触发词表…** in setup before enabling the replies. Use a new filename. The list records only fingerprints of selected cards and their extra phrases. The file is plain text, so avoid personal information. It carries no replies, accounts, chat connections, gestures, quotas or authorization. Keep the [card deck](card-decks.md) separately. Stopping the session clears the working selection.

Another room can reorder the same cards. A missing or edited card, including a change to duration, position or movement, blocks the entire import. Restore the matching deck or create a new list. The desk never substitutes a different card with a similar title. Version 1 accepts a regular file up to 16 KiB and at most twelve selected cards.

## Let the presenter react

To try a silent reaction in the independent studio, put a visible avatar layer in the starting scene and select the matching character. The built-in duck supports a greeting and a blink. Leave the speaking host disabled. In a Windows room, choose a scene with a live character. Start a recording and open **关键词回应**.

1. Choose **橘子** in the sample deck. Select **回应时打招呼**. You can choose **回应时眨眼** on a different keyword if the character supports it. **仅显示卡片** is the default for every card.
2. Review each page. Check the action label as well as the words, then confirm. The preview shows the graphic. Use a recording to judge the movement and any overlap with the graphic.
3. Trigger **模拟关键词 · 橘子**. The worker starts the gesture on the first programme sample of the reply. The character renderer can take a few frames to return a matching pose. Withdrawing the reply early cancels its movement. A short gesture can finish while the text remains visible.

A manual action or a programme cue takes priority. If the presenter is busy or the command has gone stale, only the card appears. There is no delayed gesture. A presenter change or human takeover ends an authorization that includes movements. Choose the actions again after returning to the character. Cards imported from another room carry no permissions to animate the presenter.

**Clean recordings** exclude the graphic. A visible character in the clean composition still moves. Choose **仅显示卡片** when the recording must show no audience reactions.

## Use during a show

- Connect the [YouTube or Twitch inbox](room-comments.md) for each desired destination. Check the specific chat rooms, then select sources under **关键词回应**. A reserved but inactive destination cannot provide rehearsal messages. The selected inputs control eligibility. A reply appears across all ordinary programme layouts, including local recordings and other destinations. [Clean recording](clean-recording.md) omits the graphic.
- The saved card title is always a keyword. Optional extra phrases use the same exact comparison. It must contain a letter or Chinese character. The entire message must match after trimming surrounding whitespace. English letters ignore case. Additional punctuation or words prevent a match. Duplicate selected keywords are rejected. Use a duration of 3–30 seconds. The fixed heading is **主播回复**. Only the reviewed body, colour, placement, duration and optional direction are copied from the card.
- The default interval is 15 seconds, with ten submission attempts in ten minutes. Choose 5–300 seconds, 1–100 attempts and 1–60 minutes. One account can trigger once per selected destination per activation. The interval starts on submission. The controls show the remaining interval. A failed submission or a missing confirmation after four seconds stops automatic replies. The final submitted reply may finish within the time limit.
- The desk keeps the approved copy until you stop it. Editing the saved deck does not change a running response. Stop and review again to update it. Closing the setup section does not pause an active session. Changing scenes, standby, source loss, collector retry, controller handoff or a new scene playlist ends the authorization.
- Ordinary deduplication, [local mutes](viewer-mutes.md), [held comments](comment-hold.md) and the per-account pace filter apply first. Old rows, ballots and released backlog do not start a reply. New messages need a provider timestamp inside the current window and no more than 15 seconds old. Check the computer clock. The desk considers at most one match per processing cycle and drops competing matches. It does not build a delayed reply queue.
- Automatic replies cannot replace a graphic or interrupt a scene playlist. A manual replacement takes priority. **立即撤下** removes the current graphic. Use **停止关键词回应** to end the whole authorization. Deletion, ban, local mute, source loss or a missing controller lease can remove a visible reply early. Look for **已回复上屏** after the worker reports a start sample.
- Session history identifies keyword replies by origin, direction and action. The keyword mapping, viewer identifier, input message and approved response text stay out of the event. The deck and video may contain public copy. Share them accordingly. The feature starts disabled in each session and works only with a matching worker.

## Local checks

Use FFmpeg and matching media and avatar workers as described in [live cards](live-cards.md). The Windows room exercise loads all four groups, visits every approval page and triggers a ticker via an extra phrase. The studio tests check a mixed-case English phrase, a Chinese alternative, message withdrawal, presenter gestures and redacted history. The dual receiver exercise uses synthetic comments and local RTMP listeners.

```sh
cargo test --workspace --locked -- keyword_
```

On Windows set `ORANGE_TEST_MEDIA_WORKER` to the absolute path of the packaged worker and `FFMPEG_BIN` to the directory containing FFmpeg and FFprobe. The studio tests start a real preview. Run the test executable beside a copy of the matching avatar worker in a disposable directory. The following PowerShell example uses separate room profiles so both tests start with an empty card library.

```powershell
$build = cargo test --workspace --locked --bin orange-streaming --no-run --message-format=json
if ($LASTEXITCODE) { throw 'Build failed' }
$test = $build | ForEach-Object { $_ | ConvertFrom-Json } |
    Where-Object { $_.target.name -eq 'orange-streaming' -and $_.profile.test -and $_.executable }
$avatar = Join-Path (Split-Path -LiteralPath $env:ORANGE_TEST_MEDIA_WORKER) 'orange-avatar-worker.exe'
foreach ($room in 'room_keyword_replies_require', 'room_keyword_greeting_on_a_glb') {
    $dir = (New-Item -ItemType Directory -Path (Join-Path $env:TEMP ([guid]::NewGuid().ToString()))).FullName
    $env:ORANGE_OUTPUT_TEST_HOME = $dir
    $env:LOCALAPPDATA = $dir
    Copy-Item -LiteralPath $test.executable -Destination "$dir/fixture.exe"
    Copy-Item -LiteralPath $avatar -Destination $dir
    $cases = @($room)
    if ($room -eq 'room_keyword_greeting_on_a_glb') {
        $cases += 'keyword_reaction_on_both_canvases', 'keyword_blink_on_a_vrm', 'keyword_deletion_and_feed_loss'
    }
    & "$dir/fixture.exe" --ignored --nocapture --test-threads=1 @cases
    if ($LASTEXITCODE) { throw 'Keyword check failed' }
}
```

Use a fresh PowerShell session for this check. Close it after inspecting the files in the two temporary directories.
