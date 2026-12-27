# Reuse a programme version

Orange Streaming 0.2.147 can take the opening and selected speech segments from an earlier show into a new draft. For example, keep today's welcome and product list, then append a closing segment from a previous show along with the presenter's timed greeting.

## Pick a source

- In the independent studio, open **场次与录像** and choose a session in this room. In the Windows room, use **场次记录**. Select **核对并复用本场台词和动作** to open the comparison. The [Windows guide](../packaging/windows/studio.md#复用历史节目) covers both. Studio presenter settings are available while stopped in scene mode.
- In the team desk, first select the room you want to edit. Expand **从团队排期复用节目**, choose a source room in the same team and click **读取最新节目版本**. Use **更早的节目版本** to page back. Select **核对版本** beside the booking you want. The [team guide](../packaging/windows/team-service.md#复用团队节目版本) covers saving and scheduling.

The source is the text frozen at launch or booking. It can contain lines the audience never heard. Bookings appear in descending booking ID order, including cancelled bookings. Check the date, state, source room, show number and revision. A room may have booked the same content several times. A graphics-only booking has no presenter script to reuse.

## Review and apply

The left column shows the destination draft. The right column shows the historical content, including [gesture marks](scripted-gestures.md). Each segment keeps its title, type, full text and offsets. The old catalogue, model persona, voice, review policy, caption settings, scene, loop behaviour, output routes and credentials stay out of the copy. Check for past offers and private information in the words themselves.

1. Clear **替换开场词和开场动作** to keep the current opening. To reuse only an opening, choose **清空段落选择**. The existing list stays in place.
2. Choose the items on the right. **替换段落列表** replaces the entire list with those items in their original order. **追加到末尾** keeps all current items first. Duplicates are allowed. The combined list must fit 64 segments and 48 KiB of title and speech text. The editor checks the proposed change before applying any part of it.
3. Read the resulting item count and click **将所选内容应用到草稿**. The local editors save through the normal draft store. A team edit remains local until **保存团队草稿** succeeds. A stale save cannot replace a newer server revision.
4. Use **撤销本次复用** to restore the previous words and gestures in the current editor. A further content edit, a new application, reopening the room or saving and reloading a team draft ends that undo opportunity. A change to unrelated settings survives undo.
5. Check the timing with the current voice and presenter. The studio still requires an explicit choice to enable the host. In the team calendar save the working draft before a new preflight or booking. An already scheduled or running show keeps its original version.

## Team API

Update the desktop and service together. Schema 24 already stores the source snapshots. The read operations require an active operator or administrator and use the existing team membership transaction.

```json
{"operation":"programme_versions","room":12,"before":null}
```

The index returns up to 20 entries, each with a booking ID, revision, scheduled start time, title, state, opening flag and segment count. When `more` is true, pass the last returned show ID as the exclusive `before` cursor. The index omits opening and segment text.

```json
{"operation":"programme_version","room":12,"show":47}
```

The detail response includes the room, show, revision and the selected script. The [query](../apps/team-server/src/schedule/versions.rs) projects the opening, opening marks and items directly from the booking. The editor checks the returned room, show, revision, counts and contents before preview. Loading either response leaves both rooms untouched. The normal revision-checked room update saves a prepared draft. Neither read operation can publish a show.

## Local checks

Use Windows x64 with the project FFmpeg tools, local Mandarin voice and PostgreSQL binaries. Start in a fresh PowerShell session. The team test creates its own temporary database and uses local test supervisors.

```powershell
cargo test --locked --workspace
cargo xtask package-portable
$build = (Resolve-Path target/portable-0.2.160).Path
$env:FFMPEG_BIN = (Resolve-Path target/interop/tools/ffmpeg/ffmpeg-9.0.2-essentials_build/bin).Path
$env:ORANGE_TEST_MEDIA_WORKER = Join-Path $build 'orange-media-worker.exe'
$env:ORANGE_OUTPUT_TEST_HOME = (New-Item -ItemType Directory -Path (Join-Path $env:TEMP ([guid]::NewGuid()))).FullName
cargo test --locked --workspace --bin orange-streaming -- programme_versions_reuse_in_a_new_recording --ignored --test-threads=1 --nocapture
$env:ORANGE_TEST_PG_BIN = (Resolve-Path target/postgres-tests/pgsql/bin).Path
$env:ORANGE_TEST_TEAM_SERVER = Join-Path $build 'orange-team-server.exe'
$artifacts = cargo test --locked --workspace --bin orange-streaming --no-run --message-format=json
$desk = $artifacts | ForEach-Object { $_ | ConvertFrom-Json } | Where-Object {
    $_.target.name -eq 'orange-streaming' -and $_.profile.test -and $_.executable
}
$env:ORANGE_TEST_VERSION_DESK = $desk.executable
cargo test --locked --workspace --test tenancy -- postgres_programme_versions_are_scoped_and_reusable --ignored --exact --test-threads=1 --nocapture
```

The [studio test](../apps/desktop/src/production/host/tests/reuse.rs) reads the first recording's journal through the history panel, selects part of the script, checks the saved draft and undo, then plays the revised programme in a second session. The [team test](../apps/team-server/tests/tenancy/versions.rs) exercises pagination, draft isolation, role changes and concurrent edits. Setting the test desktop path enables an additional pointer-driven check. It selects a different room in the team desk, loads a second page, compares the script, replaces the list and saves a new revision. For live transfer checks use the [team programme fixture](team-programme.md).
