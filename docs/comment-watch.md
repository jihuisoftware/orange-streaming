# Keep a local comment answer under review

The 0.2.191 studio and Windows room controls keep a short watch on a selected viewer answer. Use a matching media worker and desktop. A paused or disconnected controller must not leave a long, previously approved answer speaking indefinitely.

## During a show

1. Select a question and choose **人工拟答** or **生成待审回答**. Check the selection number and source. The desk renews the selection during drafting, review, synthesis and playback. Collapsing the inbox keeps the normal polling loop active.
2. A removal, ban or local mute invalidates approval and requests an immediate withdrawal. If the desk can no longer confirm the source, the worker stops the answer after five seconds from the last accepted observation. The same protection applies to [simulated comments](comment-rehearsal.md).
3. A warning appears when two seconds or less remain. **等待本机确认停声** means the stop has been requested. Look for **本机已停声** and a programme time, or a cancellation reporting no preceding role audio. The most recent stop is shown while no newer selection is active. A stop does not remove earlier audio from a recording or remote player.
4. Select another question to continue. A delayed renewal cannot bring the cancelled answer back. Use **打断并暂停** or [human takeover](host-return.md) for an urgent stop.

## Scope and compatibility

The worker checks the session, original request, selection number and voice generation. It uses its own monotonic clock. The desk renews roughly once per second using an observed worker timestamp. Replaying a snapshot or delaying its delivery cannot extend the deadline past five seconds from that observation. A renewal never changes the answer review deadline or grants approval.

The stop is applied on the next programme block. The worker confirms it after at least one local output accepts the block. The receipt contains numeric references, the stop reason, programme sample and local timing. It excludes comment text, account names, provider identifiers and the private selection key. The original output connection must stay valid independently of this timer.

This mechanism is for locally selected spoken answers. Ordinary announcements, operator questions, [on-screen cards](live-cards.md) and [supervised team withdrawals](team-withdrawals.md) keep their own controls. Earlier clients that do not request the watch retain explicit withdrawal and connection checks. A running desk cannot infer a moderation event that never reached its collector.

## Local checks

Use the [room test setup](room-comments.md#local-regression) with the current packaged executable, FFmpeg and a local Mandarin voice. Run each ignored desktop test in a separate process with fresh application data.

- `an_unattended_answer_stops_even_while_the_stream_is_healthy` keeps a real review active beyond five seconds, rejects unrelated renewals, approves speech, then stops polling the desk. It decodes the local recording and receiver to verify speech followed by silence on the same connection.
- `room_comments_manual_approval_and_withdrawal` exercises room controls, another desk, a delayed withdrawal and a renewed review.
- `selected_comment_to_manual_review_speech_and_archive` checks a local removal, rejection of a stale review and a later approved answer.
- `local_rehearsal_withdraws_reviews_and_records_only_approved_speech` covers the recording-only case.

The tests use synthetic events. Platform moderation delivery and real viewer playback need independent verification.
