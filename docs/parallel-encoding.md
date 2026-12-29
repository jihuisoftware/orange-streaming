# Parallel encoding and frame timing

When publishing landscape and portrait together, the worker starts the second native video encoder on a dedicated thread. A clean recording that needs its own encoder also has a dedicated thread. The primary software path stays on the programme thread. Windows hardware publishing keeps its existing asynchronous scheduling and recovery policy. Destinations using the same picture still share one encoder. Single-picture output needs no additional encoding thread.

## Reading the live panel

Open **逐帧耗时** in the studio outputs or the local room controls. It shows the frame budget, the number of frames exceeding it, mean stage times, and the timestamp and breakdown of the slowest frame so far. These values follow the programme clock and reset with a new session. Frame work excludes waiting for the next tick. At 25 fps the budget is 40 ms. At 30 fps it is about 33.33 ms.

- **输入** covers preparation before drawing, including scene advancement and source timing.
- **合成** includes building the picture and preparing the feeds. For a full-screen character this also includes waiting for the renderer. Some asynchronous encoding may already be running.
- **输出** includes local encoding, waits for the other video results and dispatch to the output queues. It cannot measure player latency.

The stages are wall-clock intervals on the programme thread. A slow frame does not by itself establish dropped frames or a faulty device. Compare the same scene at the same resolution and inspect encoder, input and receiver health. A large publish interval can include contention or waiting on a codec. The panel shows the three stages of the **same** slow frame alongside the averages. An older worker may only provide the total.

## Delivery and privacy

Each concurrent encoder opens and releases its own native objects. At most one frame per encoder is outstanding. The worker transfers ownership of the RGBA buffer and gets it back together with the encoded packets. Only the programme thread can send them. A new tick cannot overtake the current one. Keyframe requests travel with the intended frame. A shared-canvas clean recording has its own pixels, encoder headers and local feed. Public output is delivered before collecting that private result. A failed private branch is disconnected without falling back to the public pixels.

This is a synchronous frame boundary. A slow encoder can still delay a tick. A missing secondary response times out after four seconds. This safeguard does not guarantee real-time performance. External RTMP passthrough does not use this path.

## Reproduce

Run the unit checks in the workspace. For the ignored case set `FFMPEG_BIN` to the directory with FFmpeg and FFprobe and use a fresh disposable profile for `LOCALAPPDATA` and `ORANGE_OUTPUT_TEST_HOME`. Point `ORANGE_TEST_PROGRAM_WORKER` and `ORANGE_TEST_MEDIA_WORKER` at the packaged media worker.

```powershell
cargo test --workspace --locked -- native::parallel:: peak_keeps_one_actual_frame
node --test tools/test-support/native-trial-report.test.mjs
cargo test --workspace --locked --bin orange-streaming -- parallel_encoding_keeps_both_canvases_and_private_frames_in_step --ignored --nocapture --test-threads=1
```

For a reference measurement use the same test executable and a fresh profile with the packaged worker from commit `4163b6c`. Replace the test filter with `serial_encoding_reference_before_concurrent_dispatch`. Both tests use moving colour bars, timed flashes, a tone, two local RTMP receivers and a clean landscape MP4. Each checks the colour marker, flash cadence and audio and video packet timestamps. Compare cumulative publish time divided by the measured frame count. Avoid running builds alongside the measurements.

The packaged desktop command `orange-streaming --check-programme NEW.json` also records a numeric `peak_frame` for its single-canvas trial. Frame indices start at zero. Stage values are truncated to microseconds, so their sum can trail the total by up to two microseconds. The old Intel Mac trial remains below the release threshold. Parallel encoding of additional pictures does not address a single-canvas result.
