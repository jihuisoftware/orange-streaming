# Team media fades

The same standby return choices are available in [team multiview](team-multiview.md) from 0.2.164.

Since Orange Streaming 0.2.153, an operator can lower the music for an announcement, bring it back over half a second or fade out the media at the end of a team show. A scene can run without a presenter. Use matching desktop, service and playout builds. The current service uses [schema 25](team-alerts.md).

## Operate the desk

1. Sign in as an administrator or operator. Open the live team booking and expand **团队素材音量**. The node offers the control when the primary scene has a clip or a test tone and the worker reports the mix.
2. Choose **素材淡出** for silence, **降至 25%** for a quieter background, or **恢复原音量** for the booked level. You can enter an integer from 0 to 100. Select a duration from 0 to 10,000 ms and press **应用团队素材音量**.
3. Wait for the node to report the start of the fade. Follow the current percentage, target and time remaining. A new target during a fade starts at the level the audio has reached. Check the signal at the receiver when you need to verify what a viewer heard.

The percentage scales the public media mix across all output sizes. At 100% the source levels, mute settings, file envelopes and speech ducking still apply. Microphones, system audio, presenter speech and the [rundown](team-programme.md) remain independent. This operation costs no model calls. For separate local recording and monitor levels see [live media fades](live-media-fades.md).

## Standby and transfer

An emergency switch silences the programme audio and stops the fade. On a 0.2.154 team desk, click **恢复主场景…** and review the preview and destinations. If the node offers media control, choose one option before confirming.

| Option | First primary frame | After the return |
| --- | --- | --- |
| **沿用** | Use the displayed level immediately | Keep the level held at the switch. A replacement node holds **100% of the booked mix**. |
| **保持素材静音** | Set media to zero | Keep media silent until another edit. |
| **从静音淡入** | Start at zero | Rise to 1–100% over 1–10,000 ms. The initial selection is 25% over one second. |

Press **确认恢复主场景** to commit or **取消恢复** to discard. Media silence does not mute other sources. Check the microphone and system audio separately. A replacement starts on silent standby. Its mix and pending cues are independent of the original node. Older workers offer the plain return at the held level.

For a muted or fading return, the desktop sends one `return_media` cue to a worker that advertises `media_return_version` 1. The command includes both revisions and uses the existing scene switch queue. The worker rechecks the deadline, lease, host and protected sources on the first eligible frame. A late, superseded or invalid edit cannot bring the primary picture on air. A command arriving during sampling waits for the next frame. A matching scene receipt and media reading confirm the switch in a single transaction. The audit entry includes the target, duration and programme time. The plain switch still uses the original protocol.

## Request and receipt

The [team protocol](../crates/program/src/team/media_fade.rs) carries the scene revision, mix revision, target percentage and duration in a `media_fade` live cue. Reuse the request ID only for an identical retry on the same generation. The service checks membership, the active lease, the end time and a mix reading received within three seconds. It prevents concurrent edits while the previous cue or a scene switch is pending. Older workers without the reading have no controls.

The [worker](../apps/media-worker/src/mixer/team.rs) rechecks the publishing permit, scene revision and deadline before applying the edit to the next audio block. A receipt reports its first sample on the 48 kHz programme clock after submission to the outputs. The starting gain is in millionths. A missing starting gain indicates cancellation. The [service](../apps/team-server/src/control/media_fade.rs) matches the cue, its payload hash and generation before logging a result. Repeated heartbeats do not create duplicate entries. Acceptance confirms the start. A later switch or edit can interrupt the fade.

## Local regression

Run from the workspace root in PowerShell with a local PostgreSQL toolchain and FFmpeg. Adjust the tool directories to your installation. The [fixture](../apps/team-server/tests/tenancy/media_fade.rs) creates its own temporary database and uses loopback receivers. Supplying the desktop test executable also exercises the actual console buttons against the running service.

```powershell
cargo test --locked --workspace -q -- team_media_return team_media_fade team::console::
cargo xtask package-portable
$env:ORANGE_TEST_PG_BIN = (Resolve-Path target/postgres-tests/pgsql/bin).Path
$env:ORANGE_TEST_TEAM_SERVER = (Resolve-Path target/portable-0.2.173/orange-team-server.exe).Path
$env:ORANGE_TEST_MEDIA_FADE_TOOLS = (Resolve-Path target/interop/tools/ffmpeg/ffmpeg-9.0.2-essentials_build/bin).Path
$artifacts = cargo test --locked --workspace --bin orange-streaming --no-run --message-format=json
$desk = $artifacts | ForEach-Object { $_ | ConvertFrom-Json } | Where-Object {
    $_.target.name -eq 'orange-streaming' -and $_.profile.test -and $_.executable
}
$env:ORANGE_TEST_TEAM_FADE_DESK = $desk.executable
cargo test --locked --workspace --test tenancy -- postgres_team_media_fades_follow_the_leased_scene --ignored --exact --test-threads=1 --nocapture
```

The fixture decodes each RTMP capture as 48 kHz mono audio. Each measurement compares the RMS over 80 ms with a full-level reference on the same receiver and generation. The three numbers per point are the programme sample, expected ratio and measured ratio. Both ratios use 10,000 for full level. For the one-second fade from silence the expected RMS uses the linear gain over the whole window, including the first 80 ms. The desktop path checks that fade on the first primary frame after transfer and a muted return on the same node. The fixture decodes the green scene and the standby slate frame by frame. It checks the peak in the first 100 ms of the fade and the first 800 ms of the muted return. Omitting the desktop executable runs the plain switch path. This checks local audio delivery, standby and transfer. Physical devices, remote networks, sustained operation and platform accounts need separate trials.

For the compatibility check keep a 0.2.153 portable directory alongside the current version. The test starts the older processes on their original schema, then upgrades the service and database while the two supervisors remain running. This test checks that a direct combined return is rejected while the ordinary picture switch and live gain controls still work. It deliberately uses two local processes and a disposable database. Keep production components on matching versions.

```powershell
$env:ORANGE_TEST_OLD_TEAM_SERVER = (Resolve-Path target/portable-0.2.153/orange-team-server.exe).Path
cargo test --locked --workspace --test tenancy -- postgres_team_media_return_with_legacy_playout --ignored --exact --test-threads=1 --nocapture
```

[Windows operator guide](../packaging/windows/team-service.md#团队素材音量) · [Team scenes](team-scenes.md) · [Test results](progress.md)
