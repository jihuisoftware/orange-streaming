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

## Rehearse one reconnect

With both outputs enabled, select **重连横屏** or **重连竖屏**. The trial now records 22 seconds of programme time. At 11 seconds it asks the selected publisher to replace its current live connection once. This exercises the same manual reconnect command as the desk. It does not simulate an ISP outage or establish automatic retry performance. Select **不重连** or disable dual output to reset the choice.

```powershell
.\orange-streaming.exe --check-programme .\restart.json --dual-loopback --reconnect-portrait --keep-sample
```

Use exactly one of `--reconnect-portrait` and `--reconnect-landscape` for this mode. The main recording orientation is independent. The example writes four files, `restart.mp4`, `restart.landscape.mp4`, `restart.portrait.mp4` and `restart.portrait.2.mp4`. The numbered file contains the part after reconnection. Existing files are protected. The desk can save each part separately.

The report identifies the requested orientation in `reconnect`. The selected receiver must have two complete, independently decoded segments in `segments`, each within one second of 11 seconds. The sender history must show a single resumed interruption tied to the requested connection, a fresh publisher, no retries and no queue loss. The local sender gap (`gap_ms`) must be at most 1500 ms. Only this route can skip frames while waiting for a new keyframe, up to one second of frames plus two frames. The other receiver must stay on a single connection with no skips. Both its file and the single main file (`master_continuity`) must cover the full 22-second test within one second. Each file must pass the packet cadence, orientation and sound checks. The gap measures local sender events. It cannot measure player buffering.

## Reproduce from source

```powershell
cargo test --workspace --locked --bin orange-streaming -- worker::trial::
$env:ORANGE_TEST_MEDIA_WORKER = (Resolve-Path target/portable-0.2.182-reconnect/orange-media-worker.exe).Path
cargo test --workspace --locked --bin orange-streaming -- dual_trial_runs_and_cancels_through_the_desk reconnect_trial_runs_and_cancels_through_the_desk --ignored --nocapture --test-threads=1
```

The packaged desk test drives the controls, cancels one live trial, runs a second to completion and checks cleanup, file protection and diagnostics. FFmpeg is only needed for the separate [independent verification](../tools/test-support/dual-trial.mjs).
