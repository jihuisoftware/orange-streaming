# Windows 0.2.192 beta

This unsigned Windows x64 beta includes the latest local studio, room and team previews. Install only on a trusted test system. The team service requires [schema 28](team-upgrades.md). Back up the database and route files before an off-air upgrade. Local production works without a team database, an AI model or OBS.

## Open the right desk

| Start menu after installation | Portable command | Purpose |
| --- | --- | --- |
| Orange Streaming 独立工作台 | `orange-streaming.exe --scene-studio --output` | Prepare a scene, record locally or configure streaming |
| Orange Streaming | `orange-streaming.exe` | Open the room overview |
| Orange Streaming 资料管理 | `orange-streaming.exe --profile-manager` | Back up, inspect or restore the local profile |

Opening the independent studio does not start an output. Use a fresh recording folder outside the application directory.

## What changed since 0.2.191

- [Check an extracted node](node-package.md) against the trusted desktop build before starting it. The offline check needs no database or worker process.
- [Plan maintenance for a whole show](node-maintenance.md#keep-one-node-throughout-a-show) and [protect the receiver's slot during a handoff](node-transfers.md#capacity-during-a-handoff). Plan an off-air team upgrade from schema 27 to 28. The first 0.2.192 preview also used schema 27.
- A [brief private recording delay](recording-encoder-recovery.md#a-brief-delay-on-a-private-recording) can finish during the next tick while the programme keeps sending. Inspect deferred frames on the desk.
- [Check all nine protected microphone blocks](timed-microphone.md#read-the-nine-protected-blocks) and locate an extra interruption from the saved report.

## Also available from 0.2.191

- The [installed media check](native-media.md#check-the-installed-decoders) runs local MP4, MP3, M4A and WAV samples through the studio player. Open **本机试录 10 秒 → 检查素材解码** or run `orange-streaming.exe --check-media NEW_REPORT.json`. No camera, microphone or account is required.
- [Deep local folders](native-media.md#deep-local-folders-on-windows) work with media imports, recording review and exports. Keep the original files until you verify the imported copies.
- Create [silent MP4 highlights](recording-highlights.md#silent-copies) from an archive or a pinned instant replay. A silent highlight still contains the recording picture, including any private details behind omitted overlays.
- Run the [microphone lock check](timed-microphone.md#check-the-packaged-microphone-lock) before a timed contribution. An actual signal break still ends the release. A short refill burst after unlocking can now wait for the mixer without dropping the start of speech.
- Inspect [spoken interruption timing](interruptions.md), [local comment withdrawals](comment-watch.md) and [review after a YouTube page loss](comment-recovery.md). Keep the studio, service and workers on matching versions. That beta used team schema 27.

## Also available from 0.2.190

- A [timed microphone release](timed-microphone.md) now ends if the signal breaks, even when the capture process stays connected. Confirm again after a dropout.
- Check [audio sends](sound-desk.md#开播前核对声音去向) for hidden presenters and video excluded from a clean recording. The sound may still be present.
- [Window recovery](native-capture.md#short-interruptions-and-delayed-layers) clears delayed images after brief source loss. Resizing a selected window can trigger its safety cover before the next picture arrives.
- Version 0.2.190 used team schema 27. Update the desktop, service and workers together. Keep the previous package and a matching backup before upgrading.

## Also available from 0.2.189

- Track [audio and picture gaps in local rooms](room-multiview.md#find-a-missing-track-or-an-active-warning) separately.
- Review [team audio incidents](team-audio-alerts.md) by destination, then [check the recovered programme](recovery.md) on an independent receiver. With current nodes a confirmation reporting sound also requires recent audio writes.
- That release changed the team schema from 26 to 27. Stop earlier team services and nodes first. Keep the matching database backup for rollback. See [maintenance checks](team-upgrades.md).

## Also available from 0.2.188

- [Check a server before entering a key](route-check.md) in the independent studio or a local Windows room. Confirm a single handshake separately from publishing.
- [Connect over IPv4 or IPv6](dual-stack.md) with staggered TCP attempts when the server has multiple addresses. Check which family connected and how long it took in the live desk and per-connection history.
- [Save a full-size PNG](recording-stills.md) from a completed recording. Review the exact frame and optionally use local programme colors for a Windows recording.

## Also available from 0.2.187

- Open the [capture binding list](capture-bindings.md) to find missing devices in a room and reuse a reviewed source across selected layers. [Lock the capture size](native-capture.md#lock-the-reviewed-capture-size) after checking masks and crops.
- [Hold incoming comments](comment-hold.md) for manual review before selecting questions for a card or spoken answer.
- [Compare overlapping bookings](node-maintenance.md#compare-overlapping-shows) before draining a team node. The report identifies conflicts without reserving capacity.
- [Make a separate MP4 recovery copy](recording-timing.md#check-the-aac-start-of-an-older-mp4) with explicit AAC timing. New MP4 files use this format automatically.

Before upgrading, back up the profile and retain the previous installer and original recordings. Older readers may reject scenes with capture size locks or the new MP4 header. Keep the desktop and workers together. The Mac encoder changes have separate [native test requirements](parallel-encoding.md#native-frame-preparation).

## Also available from 0.2.186

- [Move and fade layers](live-placement.md#move-and-fade-on-the-same-frame) on the same frame in the independent studio or a local Windows scene room. Review landscape and portrait targets together. The operation leaves audio and capture running.
- [Save four shots](layout-memories.md) for the current scene visit. Keep one for the opening and another for a demonstration. Recall either after reconnecting the desk. Leaving the scene clears the slots.
- [Verify a saved room](booking-checks.md#verify-a-saved-rooms-packages) before scheduling. [Recheck a queued show](booking-checks.md#recheck-a-queued-show) against its frozen packages and current node capabilities. These checks do not start a show or reserve capacity.

## Also available from 0.2.185

- [Answer on screen](live-cards.md#reply-on-screen-without-speech) from one moderated comment. Type a response or use approved facts. Confirm the public text separately from the original question. No model or voice is required.
- [Compare loudness](mix-loudness.md) for stream, recorder and monitor. [Inspect input pictures](native-capture.md#check-an-input-under-the-overlays) under moving overlays.
- [Retime a single playlist visit](live-hold-timing.md) during a demonstration. Later rounds keep the reviewed duration.
- [Fit the preview](scene-studio.md#small-windows-and-wrapped-controls) to the available height in a small studio window.

## Also available from 0.2.184

- Create a separate [starter room](starter-rooms.md) without downloading files. Compare the horizontal and vertical layouts before creating a copy.
- Save a [human presenter script](prompter.md), match sections to scenes and advance when the worker confirms a take. Rehearse [corner zooms](corner-zooms.md) on either canvas.
- Group [repeated questions](repeated-questions.md) across active chats and review one original message before acting.
- [Stop the recorder on a deadline](recording-timer.md) while sending, or [rehearse a reconnect](dual-trial.md) with local receivers.

Keep the desktop and workers from the same build. Back up your profile before changing versions. Existing rooms, scene packages and operator-hold lists keep their previous minimum reader requirements.

## Try a show without an account

1. Open `target/portable-0.2.192/orange-streaming.exe` for rooms or use `--scene-studio --output` for the independent studio. Keep the whole directory together. Back up your profile before changing versions and keep recordings outside the program directory.
2. In **房间管理 → 从示例新建…** choose a room and review both layouts. Start with a recording and no network destinations. [Replace a repeated picture](image-replacement.md) in your draft. Check both layouts and the moving preview before the take.
3. Schedule a [single scene change](clock-takes.md) or the [start of a playlist](timed-playlist.md). The local programme must already be running. A confirmed change can execute with the desk closed. Use standby to cancel a pending scene change or playlist.
4. Check [audio](silence-watch.md) and [picture alerts](picture-watch.md) on the appropriate output. Both are opt-in. Inspect [the slowest frame](parallel-encoding.md) and the session history after an [encoder interruption](recording-encoder-recovery.md).
5. For a separate live session, reserve the intended routes before starting. [Review a timed start](timed-publishing.md) or give groups [different start and stop times](publishing-windows.md). A scheduled start can send live camera and microphone content while the desk is closed. [Reconnect a single destination](manual-reconnect.md) if necessary. Verify the actual platform player separately.

## Verify the build without installing

The [Windows MSI tests](../tools/xtask/tests/windows_msi.rs) check the shortcut destinations, names, launch arguments, working directories, payload hashes and embedded guard. Run with a matching build directory. Keep each MSI checksum file next to its installer.

```powershell
$env:ORANGE_TEST_MSI_CURRENT = (Resolve-Path target/installer/OrangeStreaming-0.2.192-x64.msi).Path
$env:ORANGE_TEST_MSI_PREVIOUS = (Resolve-Path target/installer/OrangeStreaming-0.2.191-x64.msi).Path
cargo test --locked -p xtask --test windows_msi -- --ignored --test-threads=1 verify_packaged_release_without_installing verify_staged_upgrade_without_installing
```

The version comparison checks family and product codes. Actual installation, upgrade, rollback and uninstall require the separate lifecycle trial in a disposable Windows account.

## Build the unsigned test packages

Use the x64 Windows Rust build environment and WiX 4. The same tool location rules apply as for [Windows packaging](release-signing.md). Run the following from the workspace root.

```powershell
cargo xtask package-beta
cargo xtask verify-beta target
```

The packager holds the packaging lock across a single Cargo build, stages and checks the portable files, then uses those executable copies to build the desktop MSI and node ZIP. It extracts the generated archives in temporary directories and checks the MSI payload, embedded installer guard, node manifest and shared files. It publishes the receipt last. The target directory must support hard links. With a custom `CARGO_TARGET_DIR`, pass that directory to the verifier.

| Output under the target directory | Use |
| --- | --- |
| `portable-0.2.192/` | Run without installing |
| `installer/OrangeStreaming-0.2.192-x64.msi` | Internal per-user installation tests |
| `installer/OrangeStreaming-Node-0.2.192-x64.zip` | [Team node deployment](team-upgrades.md) |
| `installer/OrangeStreaming-0.2.192-x64.beta.json` | Match the two archives to the verified portable manifest |

Keep both `.sha256` files beside the archives. The verifier reads the fixed paths for the current source version. It rechecks all portable payload hashes, both archives, both checksum files and the receipt, without executing or extracting the supplied packages. Other releases can coexist. If a build is interrupted, do not distribute a partial set. Use a fresh target directory for a retry. The command refuses to replace a same-version artifact.

These checks identify inconsistent local copies. A receipt supplied by the same source as the files cannot establish publisher identity. Public distribution requires the [signed release process](release-signing.md). Device trials, platform viewing, physical node failover, long runs and native macOS acceptance remain separate.
