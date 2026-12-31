# Audience polls

Use a [poll collection](poll-collections.md) to prepare multiple questions and scene links before starting a show. Each question goes through the normal preview and approval.

A choice can also suggest a [saved announcement](poll-followups.md). Try a Pet Street runoff and review the winner's introduction on both layouts. Sending the announcement, publishing totals and taking a scene are separate actions.

The controls below also work in [Windows scene rooms](room-graphics.md) from 0.2.159. Open **直播中控** there.

In the independent studio, ask a question on the programme, count numbered chat replies and review the totals before publishing them. You can also link each choice to a saved scene. When there is a clear winner, a button opens its local preview. A separate operator action takes it to air.

The feature is available in local scene programmes from 0.2.105. It uses the existing [YouTube and Twitch comment connections](../packaging/windows/platforms.md#独立工作台的观看核验与评论). The studio counts the messages it receives. It does not create a poll on the platform, post replies or require a model, virtual presenter or OBS. An external RTMP relay passes the upstream video through unchanged.

## Rehearse in Pet Street

![The Pet Street rehearsal shows the dog shot and the simulated result after the operator takes it to air](evidence/windows-0.2.105-poll-rehearsal.png)

1. Open **房间管理 → 从示例新建… → 宠物街 · 午后散步** in the independent studio and [create a local copy](starter-rooms.md). Alternatively use **房间移交** to import [PetStreet.orange-room](../assets/templates/PetStreet.orange-room).
2. In **录制与推流**, start a [local recording](studio-output.md#从本机录像开始) without any streaming destinations. Leave the separate scene playlist and card rotation off for this rehearsal.
3. Expand **观众投票** under the programme monitor. Click **宠物街示例**, expand **关联预览场景（可选）** and choose **按场景顺序关联**. Check the four assignments. You can change them individually.
4. Choose **预览投票**, inspect the two layouts and press **确认上屏并开始投票**. The lower card asks “下一站去看谁？” and is marked **模拟投票**.
5. Click **模拟投 2** twice and **模拟投 1** once. Click **提前结束投票**. The dog leads with two votes. Choose **预览领先场景** and check **等球的小狗** on the left. The output keeps its original shot. Use **切到预览** when you want viewers to see the new shot.
6. Choose **预览投票结果**. The upper card should show one cat vote and two dog votes. Press **确认发布投票结果** to display the simulated result for ten seconds. Finish the recording, then review it in **场次与录像**.

Simulation is limited to a session with no destinations. Both graphics and the session history identify it as a rehearsal. A session with reserved streaming targets cannot accept simulated votes. The Pet Street room contains static art. The app, pets and chats do not control the camera.

[Local viewer mutes](viewer-mutes.md) affect the question queue only. An eligible ballot still counts. A platform deletion or ban can remove the vote.

## Run a viewer poll

Start a local scene show and connect the intended chats under **观众评论**. Check the destination numbers and channels. In **观众投票**, select the chats to count. All selected sources must be reading and their matching outputs must be sending. A newly connected chat cannot join an open round.

Enter a question of up to 16 characters, two to four distinct choices of up to six characters each and a duration of 10 to 120 seconds. Optionally link saved scenes. Check the prompt and input numbers on the preview. Confirmation replaces the existing manual graphic or deck. Both the prompt and the results appear on all programme outputs, including destinations whose chats are excluded. The [scene card priority rules](scene-cards.md#control-a-running-show) still apply.

| Incoming event | Effect while counting |
| --- | --- |
| A single valid choice digit such as `2` or `２`, with optional surrounding whitespace | Count the first eligible message from that account in this chat. The digit bypasses the question queue. |
| A second valid choice from the same account | Ignore it while the previous vote stands. A previously ignored message never becomes a replacement vote. |
| Ordinary text such as `I vote 2` | Keep the usual moderation workflow. |
| A deletion, ban or chat clear | Remove affected votes from that chat. A later eligible message may count if the account can still post. |
| A replayed message or a message dated outside the voting interval | Never count it. |

The [per-account inbox limit](operator-replies.md#moderation) applies to ordinary questions. Valid votes, deletions and bans bypass that limit.

The same person may use different accounts or channels. The total is a count of eligible votes across participating chats. It cannot establish unique people across platforms. A source exceeding 4,096 simultaneous counted accounts cancels the round to avoid publishing a partial result.

### Closing a round

- Wait for the question to expire or click **提前结束投票**. For a live poll the desk waits five more seconds for late pages and withdrawals. Only messages timestamped inside the voting window can add votes. The operator sees counts by source and percentages across sources. The frozen totals require a new preview and confirmation before display.
- The studio uses the first observed on-air prompt and its remaining programme time to bound message timestamps. Keep the studio clock accurate. Late messages, clock differences and platform delivery delays can affect totals. This is for audience participation, not a binding election.
- A tie or zero votes gives no preview shortcut. A missing, modified or deleted linked scene cannot be opened through the shortcut. Opening a scene preview can activate bound capture devices. Check the device warning. The current programme and any running scene playlist stay in operation.
- **取消投票并清空**, replacing or withdrawing the prompt, standby, handoff to the background, a selected chat retry or a changed streaming connection cancels the round. A connection problem on an excluded source leaves it intact. The prompt expires if the desk stops renewing its three-second lease. Recording and streaming have independent controls.
- Votes stay in the current studio session. An operator can explicitly save scene and card references in a collection. After counting, the desk drops the per-voter markers for this round. The ordinary inbox retains its own bounded replay protection. History records display actions and the published numbers in choice order. It omits question text, choice labels and viewer identifiers. Video and platform playback can show the approved words.

### Break a tie or repeat a question

After counting closes, choose **预览并列加赛** when at least two options share a positive high score. Only the tied leaders appear. To ask the current question again with every current choice, including after a round with no votes, choose **预览重新投票**.

1. Check the new numbers against the first round, the linked scene previews, the two layouts and the selected chat targets. For example, if options 2 and 4 tie in Pet Street, the dog becomes 1 and the parrot becomes 2. A tie in the next round can lead to another runoff.
2. Select **确认上屏并开始加赛** or **确认上屏并开始重投**. **返回** keeps the closed tally. Once the new question is visible, counting starts from zero. Previous voters can participate again with new messages. Late messages from the prior interval and replayed messages do not count. Ask viewers to use the numbers currently shown.
3. Each follow-up keeps the question, duration and participating chat connections. A repeat after a runoff uses the reduced list. To change the choices or feeds, end the round and return to editing. The initial form and scene links stay available there.
4. Publish results separately if desired. **预览领先场景** looks up the original linked scene even after renumbering. It never sends a scene to air. A missing or modified shot still requires manual intervention.

A failed submission keeps the closed tally while its selected sources, session and standby revision remain valid. Once a new prompt is visible, the previous counts are discarded. Publish any results you want in the session history before starting the next round. The worker records round number, type and original option numbers with the aggregate. Questions, labels, scene references and viewer identities stay out of these records. A worker without follow-up support retains the original single-round controls.

## Implementation and verification

The [poll board](../crates/program/src/scene/card/poll.rs) validates the prompt or aggregate and builds one timed card. [Inbox ballots](../apps/desktop/src/production/chat/inbox/votes.rs) use scoped identity hashes and follow the same deletion rules as moderated comments. The [studio](../apps/desktop/src/production/chat/cards/poll.rs) binds approval to the output session, scene, card revision and selected feed instances. The [worker](../apps/media-worker/src/cards.rs) checks the destination connections again, renders both orientations off the frame thread and reports aggregate events.

Run the default regressions with `cargo test --locked --workspace`. For the two opt-in playback checks, build a Windows portable package and use a fresh disposable directory. Adjust the FFmpeg location to your installation.

```powershell
$env:ORANGE_TEST_MEDIA_WORKER = (Resolve-Path -LiteralPath target/portable-0.2.188/orange-media-worker.exe).Path
$env:ORANGE_OUTPUT_TEST_HOME = (New-Item -ItemType Directory -Path target/interop/polls-105).FullName
$env:FFMPEG_BIN = (Resolve-Path -LiteralPath target/interop/tools/ffmpeg/ffmpeg-9.0.2-essentials_build/bin).Path
cargo test --workspace --locked --bin orange-streaming -- production::chat::cards::poll:: production::tests::audience_poll:: --include-ignored --test-threads=1 --nocapture
cargo test --workspace --locked --bin orange-streaming -- room_runoff_recounts_both_chats_and_matches_both_canvases --ignored --test-threads=1 --nocapture
```

- [Rehearsal](../apps/desktop/src/production/tests/audience_poll.rs) imports the Pet Street room and operates the desktop controls with no destinations. It checks early closing, simulated counts and a manual preview that leaves the programme unchanged. Only the subsequent operator take puts the winning shot on air. The test then approves the result separately. Inspect `poll-rehearsal/verified.json`.
- [Dual output](../apps/desktop/src/production/chat/cards/poll/tests/output.rs) injects synthetic YouTube pages and Twitch events, checks duplicate votes, deletions, bans, the late-message cutoff and diagnostic redaction. It decodes the MP4 and both loopback RTMP feeds to check the lower prompt, the blank interval and the upper result. Inspect `audience-poll/verified.json`. Real channels and platform playback remain unverified.
