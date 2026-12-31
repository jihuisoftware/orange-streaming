# Parallel encoding and frame timing

When a generated session needs more than one encoded picture, each native video encoder runs on a dedicated thread. A clean recording can have a separate encoder on the same canvas. Windows hardware publishing keeps its existing scheduling policy. Destinations using the same picture still share one encoder. A single software picture needs no additional encoding thread.

Try the [dual-output check](dual-trial.md) before a show to exercise both encoders, two local receivers and an independent recording without using a platform account.

## Apple encoder timing

Concurrent Mac encoders can [reuse a complete second of still or repeating video](static-encoding.md) after verifying every input byte. The live timing panel reports successful reuse and the hardware selection returned by VideoToolbox when available.

An exact still can also be learned during [a one-second visit starting between clock boundaries](static-encoding.md#one-second-slides-between-clock-boundaries). This can reduce the number of VideoToolbox submissions on subsequent visits. Inspect per-output skips independently of the reuse count.

Dedicated Mac video encoder threads request the same user-initiated scheduling class as the capture audio threads. The request leaves higher inherited classes intact. It does not modify Tokio pool threads, change dispatch deadlines, extend a queue or allow late frames through. Watch both dispatch and encoding costs when testing recording failures. The full-volume check still requires zero skipped frames on both publishing connections.

For H.264, the Mac backend asks VideoToolbox for zero frame delay. The setting is optional. When a callback has already returned its access unit, the encoder can forward it immediately. Otherwise it requests completion for that presentation time. The two-output dispatch deadline and loss accounting still apply.

The Mac worker measures [AAC encoder delay](https://developer.apple.com/documentation/quicktime-file-format/appendix_g_audio_priming_handling_encoder_delay_in_aac) once before opening its first live AAC encoder. [AudioConverterPrimeInfo](https://developer.apple.com/documentation/audiotoolbox/audioconverterprimeinfo) describes conversion requirements. A reported value alone cannot verify the decoded timing of a raw packet stream.

A disposable encoder processes two short synthetic markers in memory using the programme format. The [raw decoder](../apps/media-worker/src/encode/apple/audio/calibrate.rs) bypasses the MP4 timeline. Both [marker locations](../apps/media-worker/src/encode/priming/probe.rs) must give the same unambiguous delay within 0 to 4,096 samples. If measurement fails, the worker uses the reported leading count or zero when unavailable. The probe has no access to captures, media files or the live packet queue. The main encoder, private recording branch and reconstructed tail share the result.

To align the first programme sample, the encoder adds just enough initial silence to reach a complete access unit and discards the resulting priming units. For example, 2,112 leading samples require 960 extra samples and three discarded 1,024-sample units. Discarded units do not advance the audio clock.

The [MP4 timing metadata](recording-timing.md#check-the-aac-start-of-an-older-mp4) tells a player that the source starts at the existing packet timestamps. The decoder preroll describes a dependency between packets and must not introduce a second fixed shift.

The Mac build checks the corrected raw path and separately exercises the desktop recording review. The raw check requires both markers to return to sample alignment. The operator test still requires a flash and tone within 8 ms. Numeric diagnostics distinguish the raw measurement from the signed recording offset. Both Mac architectures require a native run before acceptance.

Use the [native playlist receiver cases](native-playlists.md) to measure actual decoded onset and tail against the programme. The arithmetic test uses a synthetic packet model. It cannot verify what a particular system encoder reports or how it sounds.

## Reading the live panel

Open **逐帧耗时** in the studio outputs or the local room controls. It shows the frame budget, the number of frames exceeding it, mean stage times, and the timestamp and breakdown of the slowest frame so far. These values follow the programme clock and reset with a new session. Frame work excludes waiting for the next tick. At 25 fps the budget is 40 ms. At 30 fps it is about 33.33 ms.

- **输入** covers preparation before drawing, including scene advancement and source timing.
- **合成** includes building the picture and preparing the feeds. For a full-screen character this also includes waiting for the renderer. Some asynchronous encoding may already be running.
- **输出** includes local encoding, waits for the other video results and dispatch to the output queues. It cannot measure player latency.

The stages are wall-clock intervals on the programme thread. A slow frame does not by itself establish dropped frames or a faulty device. Compare the same scene at the same resolution and inspect encoder, input and receiver health. A large publish interval can include contention or waiting on a codec. The panel shows the three stages of the **same** slow frame alongside the averages. An older worker may only provide the total.

## Delivery and privacy

Each concurrent encoder opens and releases its own native objects. At most one frame per encoder is outstanding. For each native request the worker transfers ownership of the RGBA buffer and gets it back together with the encoded packets. A verified local match keeps the buffer on the programme thread. Only the programme thread can send them. A new tick cannot overtake the current one. Keyframe requests travel with the intended frame. A shared-canvas clean recording has its own pixels, encoder headers and local feed. Public output is delivered before collecting that private result. A failed private branch is disconnected without falling back to the public pixels.

Concurrent encoders share a 55 ms wait budget for each tick. When a concurrent picture belongs exclusively to an active local recording, [one uncompleted frame](recording-encoder-recovery.md#a-brief-delay-on-a-private-recording) can use the remaining time on the next tick after network delivery. See [recovery when an encoder stalls](recording-encoder-recovery.md) for late frame handling, keyframe requirements and recording boundaries. External RTMP passthrough does not use this path.

## Native frame preparation

Windows converts packed RGBA into limited-range BT.601 NV12. Each pair of rows supplies two luma rows and a single interleaved chroma row. The [shared converter](../crates/program/src/video/convert.rs) uses AVX2 when available and a portable implementation for the remaining pixels. It accepts separate visible rows so a caller can use different strides without copying row padding.

On Apple silicon with NEON and Intel Macs with AVX2, the worker first requests a video-range [420v source](https://developer.apple.com/documentation/corevideo/kcvpixelformattype_420ypcbcr8biplanarvideorange). It sets the [compression matrix](https://developer.apple.com/documentation/videotoolbox/kvtcompressionpropertykey_ycbcrmatrix) and the source attachment to BT.601. The [Core Video writer](../apps/media-worker/src/encode/apple/pixels.rs) checks both planes before writing directly into the locked lease. It validates dimensions, addresses, stride, capacity and overlap. If setup or the first test picture fails, the worker retries with the original opaque BGRA input before publishing any header. Other configurations continue to use BGRA. A new session must pass its own header check. Windows and Mac retain the same programme timestamps and the shared 55 ms deadline.

The deferred publishing and disk-pressure fixtures report reuse counts, recording parts, maximum destination skips and queue lag, encoder skips, late replies and the dispatch and encoding times for one peak frame. Missing measurements are marked with −1. The checks still require one uninterrupted local recording when changing routes, and no skipped frames when storage fails. A test on the Windows converter cannot establish Mac throughput or the input format selected by a particular VideoToolbox implementation.

For concurrent encoders the panel also shows the slowest completed request per picture and the last discarded late reply. See [the recovery guide](recording-encoder-recovery.md#scope-and-timing) for interpretation. Keep the 55 ms shared wait limit separate from the measured processing time.

## Reproduce

Apple silicon uses [eight-pixel NEON blocks](../crates/program/src/video/convert/neon.rs). The converter sums all four source pixels in each chroma cell before rounding. Even-width tails use the same scalar conversion as the other platforms. This avoids passing a full BGRA image to VideoToolbox when a compatible 420v pool is available.

On a Mac, run `cargo test --locked -p orange-program -- video::convert::` to compare output to the scalar reference. For an optional off-device arithmetic check, install the Rust target `aarch64-apple-darwin` and use a disposable Python 3.11+ environment with Unicorn 2.1.4. Run `python tools/test-support/apple-nv12-check.py`. It compiles the production converter into a temporary ARM executable, emulates each row pair and verifies the visible bytes and surrounding padding. It does not exercise Core Video, the encoder or real-time scheduling.

Run the byte comparisons with `cargo test --locked -p orange-program -- video::convert::`. For an optional CPU comparison on the same host, run the following without other builds in progress.

```sh
cargo test --release --locked -p orange-program -- compare_native_frame_conversion --ignored --nocapture --test-threads=1
```

The test compares all output bytes against the previous implementation before and after timing 41 conversions per method at each size. It alternates execution order and reports median and P95 nanoseconds. A conversion speedup alone cannot guarantee the end-to-end frame rate.

Run the unit checks in the workspace. For the ignored case set `FFMPEG_BIN` to the directory with FFmpeg and FFprobe and use a fresh disposable profile for `LOCALAPPDATA` and `ORANGE_OUTPUT_TEST_HOME`. Point `ORANGE_TEST_PROGRAM_WORKER` and `ORANGE_TEST_MEDIA_WORKER` at the packaged media worker.

```powershell
cargo test --workspace --locked -- native::parallel:: peak_keeps_one_actual_frame
node --test tools/test-support/native-trial-report.test.mjs
cargo test --workspace --locked --bin orange-streaming -- parallel_encoding_keeps_both_canvases_and_private_frames_in_step --ignored --nocapture --test-threads=1
```

For a reference measurement use the same test executable and a fresh profile with the packaged worker from commit `4163b6c`. Replace the test filter with `serial_encoding_reference_before_concurrent_dispatch`. Both tests use moving colour bars, timed flashes, a tone, two local RTMP receivers and a clean landscape MP4. Each checks the colour marker, flash cadence and audio and video packet timestamps. Compare cumulative publish time divided by the measured frame count. Avoid running builds alongside the measurements.

The packaged desktop command `orange-streaming --check-programme NEW.json` also records a numeric `peak_frame` for its single-canvas trial. Frame indices start at zero. Stage values are truncated to microseconds, so their sum can trail the total by up to two microseconds. The old Intel Mac trial remains below the release threshold. Parallel encoding of additional pictures does not address a single-canvas result.
