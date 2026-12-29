# Windows 0.2.181 beta

This unsigned x64 build adds [operator holds](operator-holds.md), [recording-only comment rehearsal](comment-rehearsal.md) and [local viewer mutes](viewer-mutes.md). The team database stays at schema 26. A local studio or room does not require the team database.

## Try a show without an account

1. Open `target/portable-0.2.181/orange-streaming.exe` for rooms or use `--scene-studio --output` for the independent studio. Keep the whole directory together. Back up your profile before changing versions and keep recordings outside the program directory.
2. Start with a recording and no network destinations. [Replace a repeated picture](image-replacement.md) in your draft. Check both layouts and the moving preview before the take.
3. Schedule a [single scene change](clock-takes.md) or the [start of a playlist](timed-playlist.md). The local programme must already be running. A confirmed change can execute with the desk closed. Use standby to cancel a pending scene change or playlist.
4. Check [audio](silence-watch.md) and [picture alerts](picture-watch.md) on the appropriate output. Both are opt-in. Inspect [the slowest frame](parallel-encoding.md) and the session history after an [encoder interruption](recording-encoder-recovery.md).
5. For a separate live session, reserve the intended routes before starting. [Review a timed start](timed-publishing.md) or give groups [different start and stop times](publishing-windows.md). A scheduled start can send live camera and microphone content while the desk is closed. [Reconnect a single destination](manual-reconnect.md) if necessary. Verify the actual platform player separately.

## Build the unsigned test packages

Use the x64 Windows Rust build environment and WiX 4. The same tool location rules apply as for [Windows packaging](release-signing.md). Run the following from the workspace root.

```powershell
cargo xtask package-beta
cargo xtask verify-beta target
```

The packager holds the packaging lock across a single Cargo build, stages and checks the portable files, then uses those executable copies to build the desktop MSI and node ZIP. It extracts the generated archives in temporary directories and checks the MSI payload, embedded installer guard, node manifest and shared files. It publishes the receipt last. The target directory must support hard links. With a custom `CARGO_TARGET_DIR`, pass that directory to the verifier.

| Output under the target directory | Use |
| --- | --- |
| `portable-0.2.181/` | Run without installing |
| `installer/OrangeStreaming-0.2.181-x64.msi` | Internal per-user installation tests |
| `installer/OrangeStreaming-Node-0.2.181-x64.zip` | [Team node deployment](team-upgrades.md) |
| `installer/OrangeStreaming-0.2.181-x64.beta.json` | Match the two archives to the verified portable manifest |

Keep both `.sha256` files beside the archives. The verifier reads the fixed paths for the current source version. It rechecks all portable payload hashes, both archives, both checksum files and the receipt, without executing or extracting the supplied packages. Other releases can coexist. If a build is interrupted, do not distribute a partial set. Use a fresh target directory for a retry. The command refuses to replace a same-version artifact.

These checks identify inconsistent local copies. A receipt supplied by the same source as the files cannot establish publisher identity. Public distribution requires the [signed release process](release-signing.md). Device trials, platform viewing, physical node failover, long runs and native macOS acceptance remain separate.
