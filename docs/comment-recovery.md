# Recovering from a lost YouTube chat page

A rate limit or temporary connection error normally leaves the page position intact. The collector can retry with the same cursor. If the provider rejects that cursor, some of the intervening comments, deletions or bans may be missing. The studio and team collector treat this as a break in moderation.

## For the operator

- Look for a lost-page notice or a change in the gap count. Check the affected destination. A different destination keeps its own inbox and connection.
- The studio withdraws the current selection on that source. A graphic tied to the old question loses its reference. Check [the local stop receipt](comment-watch.md) and the programme picture. Recheck the source before starting another poll or enabling automatic keyword responses.
- In a team show, pending text and drafts are cleared. Queued replies are cancelled. Active selections are marked for [withdrawal](team-withdrawals.md). Check the archive for a local stop acknowledgement. Audio already delivered to a platform cannot be recalled.
- The first replacement page can restore a pending question only when both the message and account match. It receives a new local row number. It keeps its original age and loses its candidate position. Reopen the question, check the new text and review the response again. A held question remains held.
- A question missing from that page stays excluded while its replay marker is retained. A previous selection, removal, dismissal or ban does not become a new pending question. Newly received comments follow normal admission and moderation rules.

There is no automatic recovery of missing provider events. The ten-minute age limit and existing replay-marker retention still apply. An ordinary retry can still interrupt a poll or a watched answer when its source cannot be verified. Neither outcome stops the stream or recording.

## Reproduce locally

Run `cargo test --workspace --locked -- production::chat::` to exercise local retry and recovery, including a simulated HTTP service. Use the matching packaged worker and FFmpeg setup from [room comments](room-comments.md#local-regression) to run the ignored desktop test `lost_cursor_withdraws_the_selected_comment_and_keeps_both_outputs` in a new profile.

Use the isolated PostgreSQL setup from [team withdrawals](team-withdrawals.md#local-verification) and the matching test collector. Run the ignored tenancy cases separately.

- `postgres_shortlist_upgrade_concurrency_and_moderation` checks that an intact retry preserves a draft. The lost-page case verifies redaction during the gap, stale row and approval rejection, restored identity, deduplication, removal, late replay and cancellation of a queued reply.
- Set `ORANGE_TEST_WITHDRAWAL_ROUNDS=24` for `postgres_team_withdrawal_releases_only_the_selected_answer`. In addition to the normal withdrawal sequence, the fixture invalidates a cursor during speech and replays a replacement page. Only the remaining unselected question may return. Both local receivers are decoded independently.

These exercises use synthetic provider events. Live authorization, actual moderation delivery and public playback remain separate checks.
