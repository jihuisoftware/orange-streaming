# Team answer history

Use the team calendar to check what happened to a question after live chat has closed. A selection is tied to a scheduled show and a playout generation. A new owner starts a new programme clock. Review each generation separately after a transfer.

## Reviewing a show

1. In the team workspace open the room schedule, select **查看执行记录** and choose **查看选答记录** under the relevant generation. A read-only member can view these records within their team.
2. Match the internal comment number to the command receipt. **人工拟答** lists the writer, draft number and approving member. **模型拟答** lists the selector and any acknowledged review decision. A [shortlist](comment-shortlists.md) entry alone, a direct announcement, a returned manual draft and a private operator question do not constitute a selection.
3. Check the command disposition separately from local playback. **已受理** acknowledges the command. **节目端完成** requires a completion report. **未确认完成** includes unfinished work, missing reports, rejected drafts, interruptions and failures. The last observed stage can predate a disconnect.
4. Use the start, voice onset and duration to find a passage in a receiver recording. Account for the receiver's own start time and any gaps. Confirm the result by listening to both outputs. The receipt alone cannot establish viewer playback or the exact words heard.
5. Use **较早一页**, **较新一页** and **刷新本页** to navigate. Entries are ordered by descending command ID with up to 50 per page. **本页仅看未确认完成** filters the current display. **复制整页脱敏记录** copies the entire current page as JSON, including entries hidden by the display filter.

See the [team operator guide](../packaging/windows/team-service.md#团队选答记录). For recordings made by the independent studio, use [answer replay review](answer-replay.md).

## Evidence and limits

The [media worker](../apps/media-worker/src/monitor/answers.rs) keeps the latest 16 supervised answer receipts. This includes a turn followed immediately by another command between supervisor heartbeats. It reports a local command number, turn, stage and optional timing. A receipt that has left the window before any successful report can remain unconfirmed.

- `start_48k` is the programme sample at the beginning of the line. `samples` spans the line through its final sample block. Divide by 48,000 for seconds.
- `onset_48k` is the first detected voice energy in a 20 ms window on an audible mix. It may precede the exact start by part of a window. Completion can exist without a detected onset.
- `selected_ms` is a database wall-clock timestamp in Unix milliseconds. It describes selection, independently of programme time.
- `withdrawn` records an observed removal, ban or explicit clearing of the source. Normal expiry of stored chat after a show does not set it. The service checks for withdrawal when accepting and dispatching a model approval linked to a reported turn. Compatible nodes also [stop the matching turn](team-withdrawals.md). An optional silence receipt identifies the confirmed local boundary. Earlier audio can remain in receiver buffers.

The [history query](../apps/team-server/src/control/answers.rs) reads local numeric references, review outcomes, dispatch state and media receipts. It returns no provider IDs, names, prompts, drafts, spoken wording, authentication data or recording paths. Keep exported records within the intended team because they include internal member IDs. The existing [team draft](team-replies.md) and temporary chat retention policies still apply.

## Protocol and upgrade

Back up the team database and route configuration and deploy the desktop, service, supervisors and workers together. [Schema 25](team-alerts.md) adds team alerts. [Schema 24](team-withdrawals.md) records stop confirmations. [Schema 23](../apps/team-server/src/answers.sql) preserves available legacy comment links and existing manual completion flags. It cannot identify an older model choice after its original link has already been removed. Missing timing, member decisions and comment numbers remain absent. Rollback requires matching old binaries and a pre-upgrade database backup.

Send a read request to the team endpoint using the show and generation from the run list.

```json
{
  "operation": "answer_history",
  "id": 12,
  "generation": 3,
  "before": null
}
```

The response has result `answer_history`. When `data.more` is true, supply the last entry's `receipt` as the exclusive `before` cursor. This keeps newer arrivals out of the next page. Refresh the first page to see them. The desktop export uses `orange.team-answers.v1` with the same typed page. Dispatch, review and programme completion are independent fields.

## Reproduction on Windows

Run the workspace regressions and build the portable package. Supply the 0.2.177 team binary for the previous-service check on schema 25. Use a separate test environment with PostgreSQL 17 tools, FFmpeg and a local Mandarin voice. The tests create disposable databases and loopback receivers.

```powershell
cargo test --workspace --locked
cargo xtask package-portable
$env:ORANGE_TEST_PG_BIN = (Resolve-Path target/postgres-tests/pgsql/bin).Path
$env:ORANGE_TEST_TEAM_SERVER = (Resolve-Path target/portable-0.2.179/orange-team-server.exe).Path
$env:ORANGE_TEST_OLD_TEAM_SERVER = (Resolve-Path target/portable-0.2.177/orange-team-server.exe).Path
$env:ORANGE_TEST_REPLY_TOOLS = (Resolve-Path target/interop/tools/ffmpeg/ffmpeg-9.0.2-essentials_build/bin).Path
$artifacts = cargo test --workspace --locked --bin orange-team-server --no-run --message-format=json
$helper = $artifacts | ConvertFrom-Json | Where-Object { $_.target.name -eq 'orange-team-server' -and $_.profile.test -and $_.executable }
$env:ORANGE_TEST_SHORTLIST_COLLECTOR = $helper.executable
cargo test --workspace --locked --test tenancy -- postgres_shortlist_upgrade_concurrency_and_moderation postgres_team_reply_approval_without_model_calls --ignored --test-threads=1 --nocapture
```

The [upgrade exercise](../apps/team-server/tests/tenancy/shortlist.rs) checks a retained legacy receipt, operator permissions, cancellation between approval and dispatch, three pages and a concurrent insert. The [operator trial](../apps/team-server/tests/tenancy/replies.rs) verifies zero model usage and the record after chat cleanup.

For the [model trial](../apps/team-server/tests/tenancy/answers.rs), run a local Ollama service with an already installed model that supports Chinese. Replace the model name with the local tag if needed. The test feeds two synthetic messages into the normal collector, replaces the first model draft with a fixed approved line and withdraws the second question. It decodes both receiver files and compares measured onset with the programme report.

```powershell
$env:ORANGE_TEST_ANSWER_MODEL = "gemma4:26b"
cargo test --workspace --locked --test tenancy -- postgres_model_answer_history_rejects_withdrawn_approval --ignored --exact --test-threads=1 --nocapture
```

These tests do not use live platform accounts. They leave public viewer verification, physical nodes, sustained operation and native macOS acceptance open.
