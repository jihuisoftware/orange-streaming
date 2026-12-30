# Hold incoming comments for review

Use **评论暂存** to look at a question privately before anyone can select it for a reply. In the independent studio or a Windows room with local comments, each YouTube or Twitch source has its own settings. [Recording-only rehearsal](comment-rehearsal.md) has a separate simulated source. No model is required.

## Try it with a local recording

1. Start a scene recording without publishing destinations. Open **模拟评论排练** and expand **评论暂存**. Enter `小猫` and choose **添加暂存词**.
2. Choose **模拟提问 · 小猫** and **模拟提问 · 小狗**. The cat question appears only in the hold list. The dog question goes to the normal queue. The summary by the inbox shows which source is holding comments.
3. Choose **移入待选…** on the cat question. Check its author and wording. **取消暂存操作** leaves the question on hold. **确认移入待选** puts it in the normal queue with its original arrival time. Check any active search and shortlist filters if it is not visible.
4. Use **略过暂存…** and **确认略过暂存** to drop a held comment from this desk. The desk sends nothing to chat. Changing or removing a rule never releases existing rows.
5. To answer a released question, follow the usual [card review](live-cards.md) or presenter approval steps. Release alone cannot call a model, start speech or put text on screen.

## Use separate rules on a live show

Select a destination under **观众评论**. Add up to 12 literal phrases, each up to 32 characters. The desk checks the message body. It folds ASCII letter case, converts full-width ASCII to half-width, collapses whitespace and ignores common zero-width separators. For example, `A2 杯` matches `请问Ａ２　杯多少钱` but leaves `A 2 杯` alone. Punctuation matters. There is no pattern language, fuzzy matching or automatic privacy guarantee.

Choose **先暂存所有新评论** when every new question on that source needs review. Turning it off restores any phrase rules still listed. These controls affect new ordinary comments only. Existing pending questions, the current selection and graphics already on air are unchanged. To stop an existing graphic or voice, use the normal withdrawal or interruption controls.

- Exact ballots still go to the [poll](audience-polls.md). Local viewer mutes, provider moderation and per-account pace limits still apply before a question can be held.
- A source keeps up to 40 held rows separately from its 80 ordinary pending rows. When the hold list is full the desk counts and skips new matches. Releasing into a full ordinary queue leaves the original on hold. Process another pending comment first.
- The ten-minute age limit starts at the provider timestamp. Release retains both time and identity. Replayed messages cannot bypass a hold or return after dismissal. A changed connection, replaced session or withdrawal invalidates the confirmation. Check the list again after a retry.
- Held rows are excluded from search, [shortlists](comment-shortlists.md), [repeated questions](repeated-questions.md), answer sources and graphics. A provider removal, applicable ban or local account mute also removes matching held rows. A Twitch gap clears comments but keeps the rules for reconnection.
- The [hold list](../apps/desktop/src/production/chat/inbox/hold.rs) and [review controls](../apps/desktop/src/production/chat/moderation/holds.rs) live only in this desk. Disconnecting, changing the chat room or handing off the desk clears them. Rules and held messages do not enter scene files, session exports or team moderation. This control does not change a platform's own chat settings.

## Local regression

Use an empty profile and the corresponding packaged media and avatar workers. The room case also needs FFmpeg. The studio voice case needs a local Mandarin voice.

```powershell
cargo test --workspace --locked --bin orange-streaming -- comment_hold
$env:FFMPEG_BIN = (Resolve-Path target/interop/tools/ffmpeg/ffmpeg-9.0.2-essentials_build/bin).Path
$env:ORANGE_TEST_MEDIA_WORKER = (Resolve-Path target/portable-0.2.186-comment-hold/orange-media-worker.exe).Path
$env:ORANGE_TEST_PROGRAM_WORKER = $env:ORANGE_TEST_MEDIA_WORKER
$env:ORANGE_OUTPUT_TEST_HOME = (New-Item -ItemType Directory -Path (Join-Path $env:TEMP ([guid]::NewGuid()))).FullName
$env:LOCALAPPDATA = $env:ORANGE_OUTPUT_TEST_HOME
cargo test --workspace --locked --bin orange-streaming -- comment_hold --ignored --test-threads=1 --nocapture
```
