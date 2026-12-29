# Operator replies and product announcements

A virtual presenter in the independent studio can read an operator-written answer or a line from the room's approved material. Both paths use the configured speech voice, presenter, lip sync and optional captions. Neither requires a language model. Ordinary scene recording and streaming still work without a presenter.

Use [scene narration](scene-narration.md) to schedule spoken cards. Live inserts take priority over a card reading.

Use [comment rehearsal](comment-rehearsal.md) to practice selecting a viewer question, withdrawing a draft and approving a reply without connecting a chat account.

## Rehearse a product announcement

1. In **独立场景制作**, prepare a local scene with the presenter. In the host settings, choose the character and an installed Mandarin voice. Save an approved product or knowledge entry with its name, facts and optional script.
2. Start a [local recording](studio-output.md#从本机录像开始) with no streaming destinations. Make sure the same character is visible on the programme. The presenter controls stay unavailable while the character is missing.
3. Expand **从已审资料填入插播内容**. Choose **填入话术** for the script or **填入事实** for the facts. Hover over the button to inspect the wording first. Choosing an entry fills the editable line without starting speech.
4. Check the text and press **直接播报**. This can replace the presenter's current speech. Listen to the recording and check the captions if enabled.

For a Pet Street session, download [PetStreet.csv](../assets/templates/PetStreet.csv) and use **导入 CSV** in the room materials editor. It includes four fictional animal profiles, a demo product and voting instructions. All six entries arrive as drafts. Review the wording before approving any of them. The [Pet Street sample room](scene-cards.md#try-the-room) contains artwork and cards. Add a presenter before trying spoken responses.

Try approving just **豆豆的红球** and use its script for a recording-only product announcement. To try name matching, approve **橘子** before launch. A viewer question containing **小橘猫** will bring that cat's entry to the top of the operator's suggestions.

Use [catalogue updates](catalogue-updates.md) to check a revised product list and reconcile approved scripts before launch.

For a one-off operator question, [choose approved sources before drafting](guided-answers.md). Neither a provider connection nor a model is required for a manual answer.

## Answer a selected comment

If a model fails or takes too long, [take over the draft](draft-recovery.md) while the original selection is still valid. The question and any selected cards stay together until approval, dismissal or expiry.

For scheduled team shows, see [shared review and approval](team-replies.md). For a local Windows room use [room comments](room-comments.md). The workflow below applies to the independent studio.

Use the [comment shortlist](comment-shortlists.md) to order questions before taking one for review. A successful selection consumes its pending row.

For an ambiguous question, use [指定资料…](answer-sources.md) to limit the model or manual editor to one to three approved entries for that question. The standard selection paths below remain available.

Connect a supported [YouTube or Twitch chat](../packaging/windows/platforms.md#独立工作台的观看核验与评论) for a sending destination. In **观众评论**, find the message. With the presenter on the programme and free to take a question, choose the drafting method.

| Method | What happens |
| --- | --- |
| **人工拟答** | The desk reserves a selection number and displays the original question locally. The answer starts empty. Write a response or select an approved line. No chat text goes to the model or the media worker for drafting. |
| **生成待审回答** | The selected question goes to the configured local model. Its draft remains subject to operator review. |

The presenter handles one question at a time across all chats. For operator drafts the desk checks the current question against approved names, codes and aliases. Up to three direct matches appear first, marked **相关**. It never infers a product from another viewer's question. Other approved entries remain available. Selecting a different line replaces the current edit. Check any prices or claims before approval.

Confirm the source, selection number and text. **批准并播报** sends the final wording to speech synthesis. **丢弃回答** discards the turn. The review timer uses the worker's current deadline. It includes time already spent generating a model draft. Empty responses and expired reviews cannot be approved. A channel change, deletion, ban or source disconnect can make the selection invalid. The software never posts a reply into the originating chat.

Speech and captions can reach all programme outputs and recordings. Removing a comment cannot retract audio or video already submitted to a platform.

## Moderation

Each source limits ordinary questions from the same account to three in a rolling ten-second arrival window by default. Change **同一账号每 10 秒最多收 3 条待选评论** for an individual source. The counter shows how many messages that source has filtered. This limit uses a local account marker scoped to the chat. Display names do not identify voters or senders.

- Existing deduplication runs first. Messages filtered for sending too quickly remain in the replay index, including across a reconnect to that room.
- Valid [poll ballots](audience-polls.md), deletions, bans and chat clears bypass the question limit. Votes keep their separate one-account rule.
- Each source still has an 80-item queue. A burst in one chat does not consume another chat's capacity.
- The worker checks the original output connection when accepting a question, approving a response and processing speech. Losing that connection cancels the turn. Other healthy outputs and the recorder can continue.

[Mute an account locally](viewer-mutes.md) from a question or active selection. The desk disables approval immediately and requests withdrawal of that selection. Muting does not affect another destination.

## Data and history

Only approved entries from the room at launch are available as shortcuts. After reattachment, the saved approved catalogue must match the running worker before the desk offers shortcuts. Operators can still write a manual comment reply without these shortcuts. The [desk](../apps/desktop/src/production/chat/answers.rs) drops the selected question when the review ends or its source becomes invalid. Manual responses do not enter the private conversation history.

The [voice worker](../apps/media-worker/src/live_voice.rs) reserves a turn without sending an operator draft for inference. The [answer journal](../crates/sessions/src/answers.rs) records the method, output, connection, approval and outcome. The JSONL field `studio_answer.method` is `operator` or `model`. Existing selections made before this feature retain their model classification. The archive omits identities, question text and reply text from answer receipts. A completed, approved selection supports [replay review](answer-replay.md). Direct announcements are separate from viewer selections.

## Local checks

Run `cargo test --locked --workspace` for the standard regressions. The opt-in [speech fixtures](../apps/desktop/src/production/chat/tests/studio/manual.rs) use local Mandarin synthesis, the built-in duck presenter, a fresh scratch profile, packaged workers and FFmpeg. They need no microphone, platform authorization or model. On Windows, adjust the FFmpeg directory to match your installation.

```powershell
$env:ORANGE_TEST_MEDIA_WORKER = (Resolve-Path -LiteralPath target/portable-0.2.181/orange-media-worker.exe).Path
$env:ORANGE_OUTPUT_TEST_HOME = (New-Item -ItemType Directory -Path target/interop/operator-replies-106).FullName
$env:FFMPEG_BIN = (Resolve-Path -LiteralPath target/interop/tools/ffmpeg/ffmpeg-9.0.2-essentials_build/bin).Path
cargo test --workspace --locked --bin orange-streaming -- production::chat::tests::studio::manual:: --ignored --test-threads=1 --nocapture
```

Inspect the three reports under the scratch directory.

- `quick-product/verified.json` checks selection and direct speech with only a recording.
- `manual-answers/verified.json` checks a withdrawal, a rejection, a completed response, the archive, a local MP4 and both loopback receivers.
- `manual-source-loss/verified.json` checks interruption when the selected output is disabled without a withdrawal from the desk. It also checks the healthy receiver and the recording for audio after cancellation.

These checks exercise synthetic chat events and local outputs. Platform permissions, public playback and physical equipment still need separate acceptance.
