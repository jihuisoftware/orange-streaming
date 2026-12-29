# Live cards in the independent studio

For Windows scene rooms see [Room cards and polls](room-graphics.md). Those rooms also require a live controller for manual displays and published results.

To schedule a saved card after a scene change, see [Scene cards](scene-cards.md). A manual card takes priority and cancels the scheduled card for the current visit.

Live cards let an operator put an announcement, a product note or a selected question on the programme. The independent studio supports this while recording, publishing, or doing both. The scene programme can run without a model, avatar, microphone or chat service. An external RTMP relay keeps the original encoded video and does not offer cards.

To prepare a reusable list before going live, see [card decks](card-decks.md). The saved deck is independent of the live comment editor.

[Audience polls](audience-polls.md) use the same graphic layer. Replacing an open poll with a manual card cancels voting.

For a correction inside an existing title or scrolling announcement, use [live text controls](live-text.md). The current card stays in place.

Try [comment rehearsal](comment-rehearsal.md) in a recording-only scene to preview and withdraw simulated questions without a chat account.

## Working with a card

A [shortlisted question](comment-shortlists.md) can be edited and approved for display. Showing a card leaves the question available for a separate answer.

1. Start a local scene recording or broadcast. Under the programme monitor, choose **直播信息卡 → 编辑上屏文字…**. Enter a title of up to 16 characters and a body of 1 to 72 characters. A title is optional.
2. To reuse a saved product or knowledge entry, choose **从已审核商品或知识填入…**. The editor copies the title and facts. It leaves out codes, aliases and script notes. Shorten long copy before approving it. This shortcut is unavailable after reattaching to a background session, where the open notebook may belong to a different version of the show.
3. Choose one of four accent colors and an upper or lower placement. A manual card can last 3 to 120 seconds or remain until removed. Select **预览横竖屏**. The preview shows both placements on a neutral background.
4. Check what viewers will see, then choose **确认上屏** or confirm replacement of the existing card. Check the programme monitor. The card appears in all active canvases and their recordings, including destinations enabled later. It continues across ordinary scene changes. **立即撤下** removes the current card.
5. For a viewer question, choose **编辑上屏** on a YouTube or Twitch inbox row, edit the message and preview it before confirming. The display name is omitted. Check the body for personal information and unwanted links. Viewer cards have a fixed question heading and last 3 to 30 seconds. This operation neither asks the model a question nor replies to chat.

The [operator guide](../packaging/windows/studio.md#直播信息卡) includes the Chinese control names. A recording or platform cache may still contain previously displayed content after withdrawal.

[Presenter captions](presenter-captions.md) reserve space for the moving card. Use the caption rehearsal to check upper and lower positions on both canvases before launch.

[Clean recordings](clean-recording.md) omit live cards and polls. Their spoken narration can remain audible through the recording mix.

## Lifecycle

- [The editor](../apps/desktop/src/production/chat/cards.rs) binds a preview to a session, a scene version, a standby revision, the current card revision, the output resolution and the exact edited content. A change invalidates confirmation. Comment approval also requires the same pending or selected row on the original sending connection.
- [The media worker](../apps/media-worker/src/cards.rs) checks the authenticated session, snapshot age, target and revisions. It prepares both text images away from the programme thread before replacing a card. A stale hide carries the old card ID and cannot remove its successor. An outstanding staged publication review is invalidated by a card revision change.
- [The shared renderer](../crates/program/src/scene/card.rs) wraps text separately per canvas. The 48 kHz programme clock drives a 200 ms entrance and a 200 ms timed exit. The compositor draws the card after the scene transition and before presenter captions and credits. It leaves the audio paths untouched.
- The controller renews a viewer card only while it can still identify the original chat row and connection. A delete, ban or source loss triggers withdrawal. Without fresh controller observations the worker retires the card after three seconds. Emergency cover and background handoff clear cards. Returning to the programme does not bring them back.
- Session history uses `live_card` events for the local revision, action, programme time and optional target and connection. The event excludes text, nicknames, provider IDs and control tokens. The rendered video itself includes the approved card. No card is written to the saved scene or playlist.

## Local regression

Use a local FFmpeg installation and a new scratch directory. The fixture supplies synthetic messages, a dark test scene and two loopback RTMP receivers. It does not contact either platform or require AI.

```powershell
$env:ORANGE_TEST_MEDIA_WORKER = (Resolve-Path -LiteralPath target/portable-0.2.180/orange-media-worker.exe).Path
$env:ORANGE_OUTPUT_TEST_HOME = (New-Item -ItemType Directory -Path target/interop/cards-102).FullName
$env:FFMPEG_BIN = (Resolve-Path -LiteralPath target/interop/tools/ffmpeg/ffmpeg-9.0.2-essentials_build/bin).Path
cargo test --workspace --locked --bin orange-streaming -- production::chat::cards::tests:: --include-ignored --test-threads=1 --nocapture
```

The fixture decodes the local MP4 and both receiver files, checks the upper and lower regions for text and accent pixels, and checks quiet frames before and after display. It also exercises stale requests, cross-channel deletion, source withdrawal, controller timeout, emergency cover and redacted history. It does not measure live platform delay or prove that viewers received a card.
