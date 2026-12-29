# Mute questions from a viewer

Use this in the independent studio or a [local Windows room](room-comments.md) when repeated questions are crowding the inbox. It does not require a model or presenter. Muting is local to one connected chat source. It sends no moderation request to YouTube or Twitch.

1. Expand **观众评论**. On a pending or [shortlisted](comment-shortlists.md) question choose **屏蔽此观众…**. For an active selection you can also choose **屏蔽选答 #… 的观众…**.
2. Check the destination number, question or selection number, and affected row count. **确认本地屏蔽** removes the account's pending and shortlisted questions on that source. **取消屏蔽操作** or Escape leaves the inbox unchanged. If the source reconnects or the original question disappears during confirmation, review again.
3. Check the local mute number. To reverse the filter, focus that destination, open **本地屏蔽** and choose **解除屏蔽 #…**. The list shows the newest entry first with elapsed time and the number of later questions filtered. No viewer names or question text are stored in this list.
4. Only new questions can enter after unmuting. Earlier filtered messages remain in the deduplication index. Provider bans, removals, expiry and the [per-account rate limit](operator-replies.md#moderation) still apply.

## What happens on air

An affected [answer](operator-replies.md) immediately loses local review permission. The desk requests withdrawal of the corresponding selection. A pending or visible [comment card](live-cards.md) loses its source and the desk requests removal of that specific card. The existing withdrawal and card controls retry if the command queue is busy. Check the live picture and speech status. Already transmitted audio, platform buffers and recorded frames cannot be recalled.

Other accounts with the same display name and accounts on another destination remain eligible. [Valid ballots](audience-polls.md) are independent of local question filtering. Muting neither removes an existing vote nor blocks a later valid vote. Provider deletion and ban events still update the vote totals.

Each source allows up to 64 local mutes. A temporary collector retry or Twitch transport gap preserves them. Disconnecting the source, losing its authorization, switching chats, moving the desk to the background or ending the session clears them. The account markers are held only in memory. Mutes do not enter the room file, team service, scene bundle or session history.

## Local verification

From the workspace root run the queue and moderation tests. The ignored tests require a disposable profile with `ORANGE_OUTPUT_TEST_HOME` and `LOCALAPPDATA` pointing at that directory. Set `ORANGE_TEST_PROGRAM_WORKER` and `ORANGE_TEST_MEDIA_WORKER` to the packaged media worker and `FFMPEG_BIN` to the directory containing FFmpeg and FFprobe. The answer test also needs an installed Mandarin system voice.

```powershell
cargo test --workspace --locked --bin orange-streaming -- chat::tests::multiple::moderation:: local_mute_invalidates_an_unpublished_card
cargo test --workspace --locked --bin orange-streaming -- muting_a_viewer_retires_exactly_their_live_comment_card local_mute_cancels_the_review_without_silencing_the_other_chat room_comments_only_second_destination_without_a_presenter --ignored --test-threads=1 --nocapture
```

These tests use synthetic chat messages, local receivers and native recording. They do not validate a real channel or platform permissions.
