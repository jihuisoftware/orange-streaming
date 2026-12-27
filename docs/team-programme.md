# Team presenter controls

Orange Streaming 0.2.112 lets an operator or administrator run a booked presenter script from the team console. This works with a full-screen presenter and with a presenter in the primary scene. The show can run without a language model.

[Schedule presenter actions](scripted-gestures.md) before booking a show. A replacement node drops the original opening and its gesture marks. The selected segment starts with its frozen marks when the operator resumes from a specific item.

[Compare programme versions](programme-versions.md) to reuse an earlier opening or selected items. Save any pending room edits before checking or booking the next show.

The [team media control](team-media-fades.md) is available independently of the presenter rundown. Lowering media during a spoken segment leaves the presenter and script position unchanged.

## During a broadcast

[Trigger a supported gesture](presenter-gestures.md) without pausing the script or sending a model request. Gesture revisions and segment revisions are independent.

1. Save a team room with a presenter and a nonempty rundown. Book the saved revision. Editing the room later has no effect on the live script.
2. Open **团队直播中控 → 本场节目单** on the sending show. Check the generation, cycle, segment number, type and title. Choose **刷新中控** for a new reading, or enable **自动更新进度**. Times show the presenter's position in the current segment.
3. **暂停节目单** pauses scripted speech. It leaves the outputs connected and lets an inserted answer finish. To interrupt a temporary announcement or answer, use **打断本场播报**. Wait for **已暂停** before relying on the cursor. A block already submitted for encoding may advance it once.
4. **继续节目单** continues at that cursor. **跳过本段** advances to the next segment, retaining a pause. Skipping the last item finishes a sequential rundown or goes to the first repeating item of a loop. If speech synthesis fails, use **重试合成** or choose a different segment.
5. To start a particular segment at its beginning, click **选择起播段落…**, select its title and click **确认从第 … 段播出**. This also releases a pause. Until confirmation you can cancel or press Escape. A changed revision or generation clears an unfinished selection.

The first generation includes a separate room opening if present. It plays once before the regular items. The repeating part includes any opening-type item deliberately placed in the rundown.

## After a transfer or a lost lease

A replacement starts with no script cursor. It keeps the frozen rundown and omits the separate room opening. An old dialogue turn, the prior speech position and pending instructions do not transfer. Check the titles again because the numbering can change.

- For a scene show, [verify the protective picture](recovery.md) and the equipment, then confirm the return to the primary scene. If the primary cannot be prepared, the fixed backup or pause screen has no presenter controls.
- For a full-screen presenter, confirm the new output connections. In either case, **接管后等待选段** requires explicit selection and confirmation. Returning to the main picture, finishing an announcement or refreshing the console cannot start the rundown.
- The selected item starts at the beginning and follows the booked order and loop setting. An accepted command reports a worker decision. Check the external player for actual sound.

See the [Windows operator guide](../packaging/windows/team-service.md#主持节目单控制) for the Chinese instructions.

## Protocol and compatibility

The existing `console` response gains an optional `programme` object. It has a `progress` reading, ordered `segments` with titles and kinds, a `fresh` flag and a `pending` flag. The service pairs the [compact worker status](../crates/program/src/team/programme.rs) with the [frozen booking](../apps/team-server/src/control/programme.rs). Script bodies and synthesis errors stay out of the progress response. An absent or mismatched reading disables controls.

Submit a `live_cue` for the current generation with the observed progress revision. Use the current scene control revision for a scene presenter and null for a full-screen presenter. The example starts the second item of a replacement generation.

```json
{
  "operation": "live_cue",
  "id": 42,
  "generation": 2,
  "request_id": "920cf48e95bc4ecd96c9c0abed58f100",
  "cue": {
    "kind": "programme",
    "expected": 0,
    "scene_revision": 1,
    "operation": { "action": "play_from", "index": 1 }
  }
}
```

The other actions are `pause`, `resume` and `skip`, each without an index. Use the zero-based index in the current response. Reuse a request ID only for an identical retry. The server checks team, membership, live lease, generation, scene, cursor, eligibility and a three-second status freshness window. Only one programme command can be queued or claimed at a time. An audit entry identifies the generation, action, revision and receipt. No model call is charged for a transport command.

The worker rejects a stale revision again while holding the player lock. The standby gate also checks that the primary scene is still active with the same revision. A seek invalidates an outstanding block from the earlier cursor. The existing live cue expiry, acknowledgement, role revocation and generation cleanup apply.

Schema 25 adds [team alerts](team-alerts.md). Schema 24 adds [answer stop receipts](team-withdrawals.md). Schema 23 adds [team answer history](team-answer-history.md). Schema 22 adds [shared reply review](team-replies.md). Schema 21 adds [team comment shortlists](comment-shortlists.md). Upgrade desktop, service, supervisors and media workers together. Only a supervisor with a matching media protocol and version enables these controls. A legacy replacement still drops the script. An incompatible older worker rejects the extra launch field.

## Reproduce the regression

Run `cargo test --workspace --locked` for the cursor, worker, protocol, standby and desktop interaction tests. For the [dual-output exercise](../apps/team-server/tests/tenancy/programme.rs), use a Windows development machine with a local Mandarin voice, PostgreSQL tools, FFmpeg and the two portable builds. This uses a disposable database and loopback listeners.

```powershell
$env:ORANGE_TEST_PG_BIN = (Resolve-Path -LiteralPath target/postgres-tests/pgsql/bin).Path
$env:ORANGE_TEST_OLD_TEAM_SERVER = (Resolve-Path -LiteralPath target/portable-0.2.164/orange-team-server.exe).Path
$env:ORANGE_TEST_TEAM_SERVER = (Resolve-Path -LiteralPath target/portable-0.2.165/orange-team-server.exe).Path
$env:ORANGE_TEST_PROGRAMME_TOOLS = (Resolve-Path -LiteralPath target/interop/tools/ffmpeg/ffmpeg-9.0.2-essentials_build/bin).Path
cargo test --workspace --locked --test tenancy -- postgres_membership_revocation_and_draft_isolation --ignored --exact --test-threads=1 --nocapture
```

Read the **Programme evidence** line. The test edits the room after booking, pauses and resumes a speaking presenter, skips the opening, moves the show to a spare supervisor, restores the primary scene, checks continued silence and explicitly chooses the second saved item. It decodes both audio streams independently and compares their timing. The test also checks permissions, invalid indices, duplicate IDs, stale commands and the old request after transfer. A second show uses a full-screen presenter. The fixture stops the owner process, waits for lease expiry, and checks silence before choosing the only remaining segment. Use the [transfer fixture](node-transfers.md#local-verification) options in the same run for broader scene and routing coverage.

These checks do not measure remote platform playback, speech intelligibility or failover between physical machines.
