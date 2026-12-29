# Check simultaneous landscape and portrait output

Use **本机试录 10 秒** to find out whether the local machine can encode two orientations while recording. It is available in the independent studio and the Windows room overview. Use a matched desktop and worker. Run the check away from an active broadcast.

1. Enable **同时试推横竖屏到本机**. Leave it off for the original single-recording check. Choose the main recording orientation, resolution and frame rate.
2. Choose a writable directory with space for three temporary MP4 files. The test uses colour bars and a timed tone. It does not load a room, use saved targets, open an input device, play sound or contact a platform.
3. Select **开始本机试录**. One programme sends both orientations over RTMP to two receivers bound to the computer's loopback interface. Each receiver uses its own temporary profile and random input key. The main programme records the chosen view at the same time.
4. Wait for the files to close and for the native decoder to check all three. The ten seconds refer to recorded programme time. Setup and decoding take extra time. You can cancel during the trial.
5. Compare the per-output results. Save the main sample, either received sample or the report before closing the panel. Closing or returning to settings releases the temporary recordings.

A failed test can indicate local codec contention, a recording interruption or a loopback issue. Close other high-load applications and repeat before changing your real show. This check cannot establish upstream bandwidth, platform playback, camera performance or sustained stability.

## Command line

Use a fresh JSON filename in an existing directory.

```powershell
.\orange-streaming.exe --check-programme .\dual.json --dual-loopback --keep-sample
.\orange-streaming.exe --check-programme .\portrait.json --dual-loopback --portrait --30fps --1080p
```

With `--keep-sample` the first command saves `dual.mp4`, `dual.landscape.mp4` and `dual.portrait.mp4`. The second command saves just its report. Existing report and sample paths are refused. Neither command accepts a server URL, account or streaming key.

The existing local trial verdict still applies to the main file. The new report adds two entries under `loopback`, with `target_count` set to 2 and `external_target_count` set to 0. Each receiver needs the expected orientation, one uninterrupted connection, no retries or dropped packets, an indexed recording with a consistent video cadence and 48 kHz audio, at least eight matched flash and tone pairs with none missing, and absolute P95 synchronisation error at most 100 ms. The receiver duration can differ by up to one second from the requested ten seconds to allow for initial keyframe acquisition.

## Reproduce from source

```powershell
cargo test --workspace --locked --bin orange-streaming -- worker::trial::
$env:ORANGE_TEST_MEDIA_WORKER = (Resolve-Path target/portable-0.2.182-dual-trial/orange-media-worker.exe).Path
cargo test --workspace --locked --bin orange-streaming -- dual_trial_runs_and_cancels_through_the_desk --ignored --nocapture --test-threads=1
```

The packaged desk test drives the controls, cancels one live trial, runs a second to completion and checks cleanup, file protection and diagnostics. FFmpeg is only needed for the separate [independent verification](../tools/test-support/dual-trial.mjs).
