# Operator-written team replies

A team member can write an answer to a selected YouTube comment. Another authorised member can check or revise it in the team console. The scheduled presenter speaks only the approved wording. This workflow uses the local voice and works with the model allowance set to zero. It sends no message back to the platform.

The [service handbook](../packaging/windows/team-service.md#团队人工拟答) follows the Chinese controls. The independent studio uses its own [operator reply workflow](operator-replies.md).

## Write and review

1. Open **团队直播中控** for a sending show. A compatible supervisor and media worker must report an available presenter. For a scene show, the primary picture must be active. Open the YouTube queue or filter to the [shortlist](comment-shortlists.md).
2. Choose **人工拟答** on the question. Enter up to 2,000 characters. Only the local editor sees the unsent text. **提交团队审核** stores the proposed wording temporarily on the team service. Administrators and operators can now see it beside the original question.
3. There is one shared proposal per show. Its lifetime is at most 120 seconds, ending earlier if the original comment expires. A proposal leaves the original question in its ordinary queue position. Adding it to the shortlist protects it from routine queue overflow. The service rejects competing model selection for the same question while a draft is active.
4. Check the question, proposed answer, author number and draft number. **修改待审稿** opens a local edit. Resubmitting creates a new number. **退回待审稿** discards the draft and leaves an eligible question available. Refresh the console if the record has changed.
5. Choose **核对并批准…** and **确认批准播报**. The author can approve or a different administrator or operator can approve. The console waits for outstanding presenter commands and speech to finish. A competing edit invalidates the old confirmation. The service queues the approved line once and removes the pending question.

The operator can still use **打断本场播报**. Withdrawal, a ban or disconnect before dispatch cancels a waiting answer. After a claim, compatible nodes [stop the matching answer](team-withdrawals.md) when they observe its withdrawal. A late removal cannot retract sound from receiver buffers. Check the actual stream when deciding whether to interrupt.

## Receipts and privacy

Open [team answer history](team-answer-history.md) from the run list to find a reply after the live console closes.

The console distinguishes queued, claimed, accepted, rejected, cancelled and completed replies. A completion requires a matching worker receipt for that show and generation. The receipt confirms local playout. It cannot establish that a remote viewer heard the answer. A worker shutdown or a rapid subsequent command can leave the completion unconfirmed. Verify uncertain outcomes before considering another announcement.

The draft expires on loss of its source, writer privileges, show generation or original primary scene. The service rechecks the reviewer's role and the writer's authority. Only the approved line and an internal receipt go to the presenter. The worker rejects a busy voice or standby and does not use a model, add a viewer dialogue turn or charge a model ticket.

The database temporarily holds the draft and the approved command awaiting dispatch. A pending question is cleared on selection. The worker claim clears the command payload. The operation log records member, comment, draft and command identifiers and outcomes without question or answer text. The spoken line can appear in captioned video, recordings or receiver caches. Database backups have separate retention rules.

## Deployment and protocol

Back up the team database and private route configuration, then update the service, desktop, supervisors and workers together. [Migration 24](team-withdrawals.md) adds stop acknowledgements. [Migration 23](team-answer-history.md) adds answer history. [Migration 22](../apps/team-server/src/replies.sql) adds temporary review storage and reply receipt fields. Older workers do not offer this capability. A rollback needs matching older binaries and the corresponding database backup.

For an operator, the console reports `audience.replies` on a compatible show. Read the pending comment IDs, generation, current proposal and `can_approve` before acting. A new draft can use the following request.

```json
{
  "operation": "audience",
  "show": 12,
  "generation": 3,
  "decision": {
    "kind": "draft_reply",
    "comment": 48,
    "replaces": null,
    "text": "The orange cat is sitting by the garden gate."
  }
}
```

To revise, set `replaces` to the proposal ID from the current response. To approve the exact text of draft 93, submit the following decision. Use `false` to reject it.

```json
{
  "operation": "audience",
  "show": 12,
  "generation": 3,
  "decision": {
    "kind": "review_reply",
    "comment": 48,
    "draft": 93,
    "approve": true
  }
}
```

A review carries no replacement text. Stale or ineligible operations return HTTP 409. Refresh and recheck before acting. Two identical approvals by the same reviewer on the current selection return the existing receipt. See the [review transaction](../apps/team-server/src/audience/replies.rs) and the [console editor](../apps/desktop/src/team/console/replies.rs).

## Local regression

Use isolated PostgreSQL binaries, the Windows Mandarin voice, FFmpeg and the packaged executables. The harness starts its own disposable database, feeds generated messages through the collector and binds two local RTMP listeners. It creates no real channel session.

```powershell
cargo test --workspace --locked -- team_reply
cargo xtask package-portable
$env:ORANGE_TEST_PG_BIN = (Resolve-Path target/postgres-tests/pgsql/bin).Path
$env:ORANGE_TEST_TEAM_SERVER = (Resolve-Path target/portable-0.2.158/orange-team-server.exe).Path
$env:ORANGE_TEST_REPLY_TOOLS = (Resolve-Path target/interop/tools/ffmpeg/ffmpeg-9.0.2-essentials_build/bin).Path
$artifacts = cargo test --workspace --locked --bin orange-team-server --no-run --message-format=json
$helper = $artifacts | ConvertFrom-Json | Where-Object { $_.target.name -eq 'orange-team-server' -and $_.profile.test -and $_.executable }
$env:ORANGE_TEST_SHORTLIST_COLLECTOR = $helper.executable
cargo test --workspace --locked --test tenancy -- postgres_team_reply_approval_without_model_calls --ignored --exact --test-threads=1 --nocapture
$env:ORANGE_TEST_OLD_TEAM_SERVER = (Resolve-Path target/portable-0.2.157/orange-team-server.exe).Path
cargo test --workspace --locked --test tenancy -- postgres_shortlist_upgrade_concurrency_and_moderation --ignored --exact --test-threads=1 --nocapture
```

The [live fixture](../apps/team-server/tests/tenancy/replies.rs) checks withdrawal, a demoted writer, expiry, rejection, replacement and simultaneous approval. It decodes both audio and video outputs and checks the usage counters, completion record and removal of transient text. The [upgrade fixture](../apps/team-server/tests/tenancy/shortlist.rs) also checks an unavailable presenter, a busy voice, a changed scene and disconnection before dispatch. Public account authorisation, actual audience playback, separate physical nodes, endurance and native Mac acceptance remain open.
