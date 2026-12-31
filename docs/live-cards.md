# Live cards in the independent studio

For Windows scene rooms see [Room cards and polls](room-graphics.md). Those rooms also require a live controller for manual displays and published results.

To schedule a saved card after a scene change, see [Scene cards](scene-cards.md). A manual card takes priority and cancels the scheduled card for the current visit.

Live cards let an operator put an announcement, a product note or a selected question on the programme. The independent studio supports this while recording, publishing, or doing both. The scene programme can run without a model, avatar, microphone or chat service. An external RTMP relay keeps the original encoded video and does not offer cards.

A timed operator announcement can [read its public body aloud](card-narration.md) after a separate voice approval. Questions, replies and polls stay silent.

For a limited period you can [approve fixed keyword replies](keyword-replies.md) from a saved deck. This is a separate opt-in control. The usual manual review remains available.

To prepare a reusable list before going live, see [card decks](card-decks.md). The saved deck is independent of the live comment editor.

[Audience polls](audience-polls.md) use the same graphic layer. Replacing an open poll with a manual card cancels voting.

For a correction inside an existing title or scrolling announcement, use [live text controls](live-text.md). The current card stays in place.

Try [comment rehearsal](comment-rehearsal.md) in a recording-only scene to preview and withdraw simulated questions without a chat account.

For a one-line announcement, selected question or visual reply, try a [live ticker](live-ticker.md). Review the moving text on both layouts before confirming. The same withdrawal and connection checks apply.

## Working with a card

A [shortlisted question](comment-shortlists.md) can be edited and approved for display. Showing a card leaves the question available for a separate answer.

1. Start a local scene recording or broadcast. Under the programme monitor, choose **直播信息卡 → 编辑上屏文字…**. Enter a title of up to 16 characters and a body of 1 to 72 characters. A title is optional.
2. To reuse a saved product or knowledge entry, choose **从已审核商品或知识填入…**. The editor copies the title and facts. It leaves out codes, aliases and script notes. Shorten long copy before approving it. On reattachment the shortcut requires a saved, approved catalogue that matches the presenter worker's launch digest.
3. Choose one of four accent colors and an upper or lower placement. A manual card can last 3 to 120 seconds or remain until removed. Select **预览横竖屏**. The preview shows both placements on a neutral background.
4. Check what viewers will see, then choose **确认上屏** or confirm replacement of the existing card. Check the programme monitor. The card appears in all active canvases and their recordings, including destinations enabled later. It continues across ordinary scene changes. **立即撤下** removes the current card.
5. For a viewer question, choose **编辑上屏** on a YouTube or Twitch inbox row, edit the message and preview it before confirming. The display name is omitted. Check the body for personal information and unwanted links. Viewer cards have a fixed question heading and last 3 to 30 seconds. This operation neither asks the model a question nor replies to chat.

The [operator guide](../packaging/windows/studio.md#直播信息卡) includes the Chinese control names. A recording or platform cache may still contain previously displayed content after withdrawal.

[Presenter captions](presenter-captions.md) reserve space for the moving card. Use the caption rehearsal to check upper and lower positions on both canvases before launch.

[Clean recordings](clean-recording.md) omit live cards and polls. Their spoken narration can remain audible through the recording mix.

## Reply on screen without speech

A viewer asks which animal is next. Choose **回复上屏** on that specific message in **观众评论** or **模拟评论排练**. The editor shows the original question as a private reference. The public response starts empty. The viewer's name and question are excluded from the outgoing graphic unless you type them yourself.

1. Type a response such as “下一站是猫咪小屋，随后去看小狗。” You can also select **从已审核商品或知识填入…** to copy the facts of an available approved item. The heading stays **主播回复** or **模拟回复**. The shortcut excludes titles, aliases, private codes and script notes. Check the wording, remove personal information and shorten it to 1–72 characters.
2. Choose position, color and a 3–30 second duration. Click **预览横竖屏** to review both graphics. Nothing appears on the programme before **确认回复上屏** or **确认用回复替换当前信息卡**. Replacing a poll stops voting. With an older worker the button is unavailable.
3. The answer appears on all active canvases and ordinary recordings. Clean recordings omit it. The desk marks the source row **已回复上屏** after it observes the worker's start sample. This marker lasts only while the row remains in the inbox. The row stays available for follow-up or a separately approved spoken answer. The marker does not confirm platform playback.
4. Choose **立即撤下** to remove it. Deletion, a ban, a local mute, loss of the source connection or expiry of the controller lease also withdraws the card. Removing the row before approval discards the draft. Displaying a reply never posts to the provider, calls a model, starts speech or saves a spoken answer.

The worker receives the approved graphic and originating destination and connection. It validates the reply separately from a viewer question. The **直播信息卡** event in session history identifies a reply without storing the original message, answer, nickname or provider ID. To practise without a channel use [recording-only rehearsal](comment-rehearsal.md).

### Verify the reply path

Use the isolated setup below with a matching packaged worker. These four ignored cases exercise two local receivers, the recording, viewer removal, dropped heartbeats and recording pause. Run from the workspace root.

```powershell
cargo test --locked --workspace -- visual_reply reply_title screen_reply
cargo test --locked --bin orange-streaming -- on_screen_replies_follow_one_viewer_and_never_start_speech rehearsal_reply_expires_on_pause_and_cannot_be_replayed room_rehearsal_publishes_reviewed_facts_as_a_reply_and_withdraws_it room_visual_reply_follows_the_origin_then_yields_to_a_poll --ignored --nocapture --test-threads=1
```

The two Windows room cases also require `LOCALAPPDATA` to point at the disposable `ORANGE_OUTPUT_TEST_HOME` directory.

## Lifecycle

- [The editor](../apps/desktop/src/production/chat/cards.rs) binds a preview to a session, a scene version, a standby revision, the current card revision, the output resolution and the exact edited content. A change invalidates confirmation. Comment approval also requires the same pending or selected row on the original sending connection.
- [The media worker](../apps/media-worker/src/cards.rs) checks the authenticated session, snapshot age, target and revisions. It prepares both text images away from the programme thread before replacing a card. A stale hide carries the old card ID and cannot remove its successor. An outstanding staged publication review is invalidated by a card revision change.
- [The shared renderer](../crates/program/src/scene/card.rs) wraps text separately per canvas. The 48 kHz programme clock drives a 200 ms entrance and a 200 ms timed exit. The compositor draws the card after the scene transition and before presenter captions and credits. It leaves the audio paths untouched.
- The controller renews a viewer card only while it can still identify the original chat row and connection. A delete, ban or source loss triggers withdrawal. Without fresh controller observations the worker retires the card after three seconds. Emergency cover and background handoff clear cards. Returning to the programme does not bring them back.
- Session history uses `live_card` events for the local revision, action, programme time and optional target and connection. The event excludes text, nicknames, provider IDs and control tokens. The rendered video itself includes the approved card. No card is written to the saved scene or playlist.

## Local regression

Use a local FFmpeg installation and a new scratch directory. The fixture supplies synthetic messages, a dark test scene and two loopback RTMP receivers. It does not contact either platform or require AI.

```powershell
$env:ORANGE_TEST_MEDIA_WORKER = (Resolve-Path -LiteralPath target/portable-0.2.188/orange-media-worker.exe).Path
$env:ORANGE_OUTPUT_TEST_HOME = (New-Item -ItemType Directory -Path target/interop/cards-102).FullName
$env:FFMPEG_BIN = (Resolve-Path -LiteralPath target/interop/tools/ffmpeg/ffmpeg-9.0.2-essentials_build/bin).Path
cargo test --workspace --locked --bin orange-streaming -- production::chat::cards::tests:: --include-ignored --test-threads=1 --nocapture
```

The fixture decodes the local MP4 and both receiver files, checks the upper and lower regions for text and accent pixels, and checks quiet frames before and after display. It also exercises stale requests, cross-channel deletion, source withdrawal, controller timeout, emergency cover and redacted history. It does not measure live platform delay or prove that viewers received a card.
