# Comment rehearsal in a local recording

Practice moderation, question graphics and presenter replies with three simulated viewers in the independent studio or a Windows scene room. The inbox runs in memory. No chat account, RTMP server, OBS, microphone, presenter or model is needed to record a question card.

Try the [repeated question rehearsal](repeated-questions.md#local-rehearsal) with two different simulated viewers and the same example.

To test a bounded automatic interaction without a chat account, [rehearse a keyword](keyword-replies.md) with the Pet Street response cards. The simulated button submits a message as the currently selected rehearsal viewer.

Use [comment holds](comment-hold.md) to send selected phrases to a separate review list before trying any card or speech action.

## Record a question

1. Select a native scene and a recording folder. Leave every output destination empty. In the independent studio, a local rehearsal that omits all saved destinations also works. A session with reserved destinations, including **先录像，手动开始推流**, cannot use simulated comments.
2. Start recording. Wait for the programme to run and the recording to start writing. Expand **模拟评论排练**. Pick **1 号**, **2 号** or **3 号**. Choose a sample about a cup, a cat or a dog, or enter 1–200 characters and click **加入模拟评论**. Use fictional content.
3. Click **加入候选** to shortlist a question. Try [muting one viewer](viewer-mutes.md) and submitting a question as another. Neither shortlisting nor typing displays anything in the programme.
4. Choose **编辑上屏**, check the wording and use **预览横竖屏**. Click **确认上屏**. The recording shows **模拟提问** for the selected duration (3–30 seconds). Use **撤回全部模拟评论** to clear the queue and request removal of the linked display and cancellation of any selected reply.
5. Stop recording and inspect the local video. Withdrawal cannot erase frames or sound already recorded. Keep rehearsal files separate from material intended for publication.

To rehearse a [moving question](live-ticker.md), choose **向左滚动** or **向右滚动** in the card editor. Try pausing the preview, change direction and preview again. After confirmation, withdraw the simulated question and verify its removal in the recording.

## Rehearse a visual reply

Choose **模拟提问 · 小猫** and then **回复上屏**. Enter a fictional answer, preview both layouts and confirm. Verify **模拟回复** in the recording. Withdraw the source row or pause the recording, then resume and check that the graphic stays off. See [reply cards](live-cards.md#reply-on-screen-without-speech).

## Rehearse a spoken answer

Add a presenter with a configured voice to the programme scene. Select **人工拟答** for a new simulated question. Type the reply or use an approved script. Check the draft, then approve playback in the presenter controls. To test cancellation, withdraw the questions before approving. See [operator replies](operator-replies.md) for voice setup and review. Choosing model drafting explicitly sends the selected question to the configured local model.

The current [answer watch](comment-watch.md) applies to spoken rehearsals too. It expires independently of the recording, even if the same recording continues in the background.

## Boundaries

- The media worker issues a recording reference only to an eligible local scene. It checks that reference for new question cards, selections, approval and continued playback. A pause, recorder restart or change of recording epoch invalidates the old reference. Submit a fresh question after resuming.
- Simulated viewers have no platform connection. They cannot contribute live votes. [Poll simulation](audience-polls.md) uses separate controls. Rehearsal selections have their own event label in local history and do not count as platform answers.
- Closing the controls, losing the programme or ending recording can interrupt a rehearsal. To publish after practising, start a separate session with real destinations. External relays, full-screen avatars outside a scene and team broadcasts do not use this inbox.

## Verification

With packaged workers and FFmpeg configured as in [studio output](studio-output.md), use an isolated test profile. On Windows the speech case also needs a local Mandarin voice. The reserved-output test binds only a loopback listener.

```powershell
cargo test --locked --workspace --bin orange-streaming -- local_rehearsal_withdraws_reviews_and_records_only_approved_speech rehearsal_card_records_only_after_review_and_dies_on_pause deferred_publishing_refuses_rehearsal_before_connecting room_rehearsal_withdraws_a_simulated_question_on_screen --ignored --test-threads=1 --nocapture
```

Inspect the decoded audio levels before and after approval, card regions before and after withdrawal or pause, refusal of stale edits and approvals, and zero connections to the reserved address. These tests do not verify a provider login or real viewer delivery.
