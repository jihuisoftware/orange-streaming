# Native playlist checks

Run the [shared script](../tools/test-support/playlist-checks.sh) from the workspace root with a packaged media worker built from the same sources. Use Git Bash on Windows or a POSIX shell on macOS. Supply a fresh absolute output directory for each group.

```sh
# Set ORANGE_TEST_MEDIA_WORKER to the absolute path of the packaged executable.
export ORANGE_TEST_MEDIA_WORKER
sh tools/test-support/playlist-checks.sh controls "$PWD/target/playlist-controls"

# For this group set FFMPEG_BIN to the directory containing both tools.
export FFMPEG_BIN
sh tools/test-support/playlist-checks.sh receivers "$PWD/target/playlist-receivers"
```

- **Controls** runs six cases with no FFmpeg installation required. The cases cover both transition tours, operator commands, a full 32-entry list and two ways to end the last hold. The script requires both control reports.
- **Receivers** runs three cases with seven sets of measurements. A landscape receiver, a portrait receiver and the local MP4 must agree on the programme timing. Scheduled starts and operator holds each run at 25 and 30 fps. The trimmed ending also runs at 30 fps with recording-only audio to check that neither sender leaks the tone.
- The extended two-pass media test still uses [the packet audit](../tools/test-support/scene-playlist.mjs). See [studio output](studio-output.md) for the full rehearsal.

The script compares Cargo's ignored test inventory against all three groups and checks the pass count. Each run writes `inventory.txt` and `tests.log`. A missing tool, omitted test or missing report fails the corresponding check. The local worker and receivers use synthetic media and loopback addresses. No platform account or input device is needed.

## Packaging and automation

The default [Mac build](../packaging/macos/build.sh) runs controls. Set `ORANGE_TEST_STUDIO_LOOPBACK=1` with Node, FFmpeg and FFprobe available to include receivers and the extended audit. The build passes its Rust target as the script's third argument to reuse the native build directory.

[Native CI](../.github/workflows/native.yml) requires both groups on Windows x64, Apple silicon and Intel Mac. The receiver step runs separately so that a missing decoder can be distinguished from an app build failure. Pushes keep the current run and the newest waiting revision. Use a manual run to check a particular revision independently.

Check each job's commit and conclusion before recording acceptance. Local Windows results leave native Mac, real-device and platform trials open.
