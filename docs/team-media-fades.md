# Team media fades

In Orange Streaming 0.2.153, an operator can lower the music for an announcement, bring it back over half a second or fade out the media at the end of a team show. A scene can run without a presenter. Use matching desktop, service and playout builds. The service continues to use database schema 24.

## Operate the desk

1. Sign in as an administrator or operator. Open the live team booking and expand **团队素材音量**. The node offers the control when the primary scene has a clip or a test tone and the worker reports the mix.
2. Choose **素材淡出** for silence, **降至 25%** for a quieter background, or **恢复原音量** for the booked level. You can enter an integer from 0 to 100. Select a duration from 0 to 10,000 ms and press **应用团队素材音量**.
3. Wait for the node to report the start of the fade. Follow the current percentage, target and time remaining. A new target during a fade starts at the level the audio has reached. Check the signal at the receiver when you need to verify what a viewer heard.

The percentage scales the public media mix across all output sizes. At 100% the source levels, mute settings, file envelopes and speech ducking still apply. Microphones, system audio, presenter speech and the [rundown](team-programme.md) remain independent. This operation costs no model calls. For separate local recording and monitor levels see [live media fades](live-media-fades.md).

## Standby and transfer

An emergency switch silences the programme audio and stops the fade. On the same running node, returning from standby keeps the level reached at the switch. If a different node takes over, it starts in silent standby. **Returning to primary on the new node restores 100% of the booked mix**, even if the previous operator had faded the media to zero. Review the booked level before returning to primary. Set a new level once the primary is live. Transient levels and queued edits stay with their original generation.

## Request and receipt

The [team protocol](../crates/program/src/team/media_fade.rs) carries the scene revision, mix revision, target percentage and duration in a `media_fade` live cue. Reuse the request ID only for an identical retry on the same generation. The service checks membership, the active lease, the end time and a mix reading received within three seconds. It prevents concurrent edits while the previous cue or a scene switch is pending. Older workers without the reading have no controls.

The [worker](../apps/media-worker/src/mixer/team.rs) rechecks the publishing permit, scene revision and deadline before applying the edit to the next audio block. A receipt reports its first sample on the 48 kHz programme clock after submission to the outputs. The starting gain is in millionths. A missing starting gain indicates cancellation. The [service](../apps/team-server/src/control/media_fade.rs) matches the cue, its payload hash and generation before logging a result. Repeated heartbeats do not create duplicate entries. Acceptance confirms the start. A later switch or edit can interrupt the fade.

## Local regression

Run from the workspace root in PowerShell with a local PostgreSQL toolchain and FFmpeg. Adjust the tool directories to your installation. The [fixture](../apps/team-server/tests/tenancy/media_fade.rs) creates its own temporary database and uses loopback receivers. Supplying the desktop test executable also exercises the actual console buttons against the running service.

```powershell
cargo test --locked --workspace -q -- team_media_fade team::console::
cargo xtask package-portable
$env:ORANGE_TEST_PG_BIN = (Resolve-Path target/postgres-tests/pgsql/bin).Path
$env:ORANGE_TEST_TEAM_SERVER = (Resolve-Path target/portable-0.2.153/orange-team-server.exe).Path
$env:ORANGE_TEST_MEDIA_FADE_TOOLS = (Resolve-Path target/interop/tools/ffmpeg/ffmpeg-9.0.2-essentials_build/bin).Path
$artifacts = cargo test --locked --workspace --bin orange-streaming --no-run --message-format=json
$desk = $artifacts | ForEach-Object { $_ | ConvertFrom-Json } | Where-Object {
    $_.target.name -eq 'orange-streaming' -and $_.profile.test -and $_.executable
}
$env:ORANGE_TEST_TEAM_FADE_DESK = $desk.executable
cargo test --locked --workspace --test tenancy -- postgres_team_media_fades_follow_the_leased_scene --ignored --exact --test-threads=1 --nocapture
```

The fixture decodes each RTMP capture as 48 kHz mono audio. Each measurement compares the RMS over 80 ms with a full-level reference on the same receiver and generation. The three numbers per point are the programme sample, expected ratio and measured ratio. Both ratios use 10,000 for full level. This checks local audio delivery, standby and transfer. Physical devices, remote networks, sustained operation and platform accounts need separate trials.

[Windows operator guide](../packaging/windows/team-service.md#团队素材音量) · [Team scenes](team-scenes.md) · [Test results](progress.md)
