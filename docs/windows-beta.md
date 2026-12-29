# Windows 0.2.182 beta

This unsigned Windows x64 beta includes the latest local studio, room and team previews. Install only on a trusted test system. The team service still uses database schema 26. Local production works without a team database, an AI model or OBS.

## Open the right desk

| Start menu after installation | Portable command | Purpose |
| --- | --- | --- |
| Orange Streaming 独立工作台 | `orange-streaming.exe --scene-studio --output` | Prepare a scene, record locally or configure streaming |
| Orange Streaming | `orange-streaming.exe` | Open the room overview |
| Orange Streaming 资料管理 | `orange-streaming.exe --profile-manager` | Back up, inspect or restore the local profile |

Opening the independent studio does not start an output. Use a fresh recording folder outside the application directory.

## What changed since 0.2.181

- Move or resize [live layers](live-placement.md) and [adjust an armed countdown](take-delay.md) without replacing the approved shot.
- Store [two live mixes](mix-memories.md) and [release a locked microphone temporarily](timed-microphone.md). Review sends before making audio public.
- [Revise the end of a publishing window](publishing-windows.md) or [plan a recording folder change](recording-relocation.md) while the programme continues.
- Prepare [guided answers](guided-answers.md) and run [poll runoffs and repeats](audience-polls.md) with the original scene links.
- Review [node maintenance](node-maintenance.md) before a planned service interruption.

Keep the desktop and workers from the same build. Back up your profile before changing versions. Existing rooms, scene packages and operator-hold lists keep their previous minimum reader requirements.

## Try a show without an account

1. Open `target/portable-0.2.182/orange-streaming.exe` for rooms or use `--scene-studio --output` for the independent studio. Keep the whole directory together. Back up your profile before changing versions and keep recordings outside the program directory.
2. Start with a recording and no network destinations. [Replace a repeated picture](image-replacement.md) in your draft. Check both layouts and the moving preview before the take.
3. Schedule a [single scene change](clock-takes.md) or the [start of a playlist](timed-playlist.md). The local programme must already be running. A confirmed change can execute with the desk closed. Use standby to cancel a pending scene change or playlist.
4. Check [audio](silence-watch.md) and [picture alerts](picture-watch.md) on the appropriate output. Both are opt-in. Inspect [the slowest frame](parallel-encoding.md) and the session history after an [encoder interruption](recording-encoder-recovery.md).
5. For a separate live session, reserve the intended routes before starting. [Review a timed start](timed-publishing.md) or give groups [different start and stop times](publishing-windows.md). A scheduled start can send live camera and microphone content while the desk is closed. [Reconnect a single destination](manual-reconnect.md) if necessary. Verify the actual platform player separately.

## Verify the build without installing

The [Windows MSI tests](../tools/xtask/tests/windows_msi.rs) check the shortcut destinations, names, launch arguments, working directories, payload hashes and embedded guard. Run with a matching build directory. Keep each MSI checksum file next to its installer.

```powershell
$env:ORANGE_TEST_MSI_CURRENT = (Resolve-Path target/installer/OrangeStreaming-0.2.182-x64.msi).Path
$env:ORANGE_TEST_MSI_PREVIOUS = (Resolve-Path target/installer/OrangeStreaming-0.2.181-x64.msi).Path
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
| `portable-0.2.182/` | Run without installing |
| `installer/OrangeStreaming-0.2.182-x64.msi` | Internal per-user installation tests |
| `installer/OrangeStreaming-Node-0.2.182-x64.zip` | [Team node deployment](team-upgrades.md) |
| `installer/OrangeStreaming-0.2.182-x64.beta.json` | Match the two archives to the verified portable manifest |

Keep both `.sha256` files beside the archives. The verifier reads the fixed paths for the current source version. It rechecks all portable payload hashes, both archives, both checksum files and the receipt, without executing or extracting the supplied packages. Other releases can coexist. If a build is interrupted, do not distribute a partial set. Use a fresh target directory for a retry. The command refuses to replace a same-version artifact.

These checks identify inconsistent local copies. A receipt supplied by the same source as the files cannot establish publisher identity. Public distribution requires the [signed release process](release-signing.md). Device trials, platform viewing, physical node failover, long runs and native macOS acceptance remain separate.
