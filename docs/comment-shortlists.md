# Comment shortlists

An operator can save a place for a viewer's question before choosing how to answer it. For example, a presenter can cover questions about a cat together and keep the dog questions for the next scene. The studio can do this without a presenter or model.

Use [多人同问](repeated-questions.md) to find repeated questions across the current queue or the shortlist. Open an original comment to take an action.

In the independent studio or a Windows scene room, [hold incoming comments](comment-hold.md) before they reach this queue. Held rows cannot be shortlisted until released.

## Working the queue

1. In the independent studio or a [Windows room](room-comments.md), open **观众评论**. Choose **加入候选** on a YouTube or Twitch message. In the team console use the same button on a pending YouTube comment while the show is sending.
2. The first addition is first in the queue. Choose **只看候选** to focus on the shortlist. **置顶** moves a question to the front. **前移** and **后移** swap adjacent questions. Leave the group view and clear the destination and text filters before reordering. Rank numbers describe the complete shortlist.
3. **移出候选** returns a message to normal arrival order. **略过** removes it from consideration. Uncheck **只看候选** to see the other messages.
4. Choose the next action explicitly. In the studio, [prepare a card](live-cards.md), [write a reply](operator-replies.md), [pick approved material](answer-sources.md) or request a model draft. A card still needs preview and approval. Displaying it leaves the question available for a reply. In the team console, [write and review a shared reply](team-replies.md) or request a model draft before approving speech.

Changing the order sends no reply, launches no inference, spends no call allowance and puts nothing on screen. An accepted selection consumes the pending row. A rejected local submission leaves it available. Platform withdrawal after selection follows the existing cancellation and review process. A removal cannot retract a recording or a platform cache.

For repeated questions in the independent studio or a Windows room, [mute the viewer on that source](viewer-mutes.md). This removes matching shortlisted rows without changing the order of other viewers or sending a platform action.

## Retention and isolation

| Property | Independent studio | Team console |
| --- | --- | --- |
| Scope | One local desk across its connected YouTube and Twitch destinations | One scheduled show shared by authorised operators and administrators |
| Shortlist | Up to 20 across all destinations | Up to 20 per show |
| Pending limit | 80 per destination including shortlisted rows | 80 per show including shortlisted rows |
| Overflow | Evict the oldest ordinary question on that destination | Keep shortlisted rows and the newest ordinary questions |
| Lifetime | Ends on source removal, release to background or session end | Survives a service restart while a pending row is eligible |
| Moderation | Provider removals, bans, clear events, source shutdown, dismissal and expiry remove affected rows | Removal, ban, dismissal, selection, expiry, credential revocation and disconnection remove affected rows |

A question still expires ten minutes after its provider timestamp. A higher rank never extends that deadline. The desk adds a rank to the original pending row. No second copy of the comment is saved in the show, a card deck, a scene or a diagnostic export. The team service retains pending comments in the existing database under its normal retention rules. Database backups have their own lifetime. Review the [operator instructions](../packaging/windows/studio.md#候选评论) and [platform limits](../packaging/windows/platforms.md).

## Team upgrade and concurrent operators

Back up the team database and route configuration before upgrading. [Migration 24](team-withdrawals.md) adds stop acknowledgements. [Migration 23](team-answer-history.md) records selections after chat cleanup. [Migration 22](team-replies.md) adds shared review. [Migration 21](../apps/team-server/src/shortlist.sql) adds a nullable pending rank and a per-show edit revision. Existing pending rows start unranked. Deploy the service, desktop, supervisors and workers together. A new desktop hides the controls when the feed has no shortlist. To roll back, use a matching earlier backup and binaries. See the [service handbook](../packaging/windows/team-service.md#团队候选评论).

A console reads the current order from `audience.shortlist`. The following example promotes the second item to the front. Use the current schedule, generation, revision and internal IDs from a single console response.

```json
{
  "operation": "audience",
  "show": 12,
  "generation": 3,
  "decision": {
    "kind": "shortlist",
    "comment": 48,
    "change": "first",
    "expected": { "revision": 7, "ids": [31, 48] }
  }
}
```

The supported changes are `add`, `remove`, `first`, `earlier` and `later`. The [service](../apps/team-server/src/audience.rs) checks team membership and locks the schedule and its source in collector order. It verifies the current generation, active show, eligible question, revision and complete ordered list before changing ranks. If another operator edits, or moderation removes a listed message, an outdated change returns HTTP 409. Refresh the console and reassess the order. The audit records the operation, local comment ID and revision, with no viewer name or message body.

## Local regression

The following Windows commands use synthetic chat messages, isolated profiles and loopback listeners. The manual speech test needs a local Mandarin voice. Set the FFmpeg directory to the installed test tools.

```powershell
cargo test --locked --workspace
cargo xtask package-portable
$env:FFMPEG_BIN = (Resolve-Path target/interop/tools/ffmpeg/ffmpeg-9.0.2-essentials_build/bin).Path
$env:ORANGE_TEST_MEDIA_WORKER = (Resolve-Path target/portable-0.2.182/orange-media-worker.exe).Path
$env:ORANGE_TEST_PROGRAM_WORKER = $env:ORANGE_TEST_MEDIA_WORKER
$env:ORANGE_OUTPUT_TEST_HOME = (New-Item -ItemType Directory -Path (Join-Path $env:TEMP ([guid]::NewGuid()))).FullName
cargo test --locked --workspace --bin orange-streaming -- selected_comment_to_manual_review_speech_and_archive manual_and_moderated_cards_share_the_programme_clock --ignored --test-threads=1 --nocapture
```

The [team exercise](../apps/team-server/tests/tenancy/shortlist.rs) starts a private, password-protected PostgreSQL cluster on loopback and seeds a pending row using the previous service. It starts the upgraded service and drives real HTTP requests. A [fixture](../apps/team-server/src/audience/shortlist_fixture.rs) feeds synthetic provider events to the collector's normal commit path. Supply the previous 0.2.177 build separately for the upgrade check. Omit the old server variable for a fresh schema 25 run.

```powershell
$env:ORANGE_TEST_PG_BIN = (Resolve-Path target/postgres-tests/pgsql/bin).Path
$env:ORANGE_TEST_OLD_TEAM_SERVER = (Resolve-Path target/portable-0.2.177/orange-team-server.exe).Path
$env:ORANGE_TEST_TEAM_SERVER = (Resolve-Path target/portable-0.2.182/orange-team-server.exe).Path
$artifacts = cargo test --locked --workspace --bin orange-team-server --no-run --message-format=json
$helper = $artifacts | ConvertFrom-Json | Where-Object { $_.target.name -eq 'orange-team-server' -and $_.profile.test -and $_.executable }
$env:ORANGE_TEST_SHORTLIST_COLLECTOR = $helper.executable
cargo test --locked --workspace --test tenancy -- postgres_shortlist_upgrade_concurrency_and_moderation --ignored --exact --test-threads=1 --nocapture
```

The two operators race on one order. Tests also exercise an unrelated team, a viewer, an outdated generation, service restart, overflow, withdrawal, ban, retry, selection, expiry and disconnection. These checks do not establish real platform behaviour, public playback, multi-machine failover or long-run performance.
