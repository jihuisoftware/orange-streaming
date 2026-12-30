# Recording timing checks

Orange Streaming 0.2.118 checks local FLV and fragmented MP4 recordings from studio and room history. A correctly finalized container can still be missing the end of its audio. These checks help choose where to listen or inspect frames after a show.

## Inspect a recording

1. End the session and open **场次与录像** in the studio or **场次记录** in a room. Choose **检查本场全部分段**. The reader opens one original at a time in session order. It skips expired entries, excludes recovery copies and never searches the folder. A missing or unreadable file gets its own result and the next segment still runs.
2. Select **只看需复查分段** to focus on unfinished files, changed sizes, invalid tails, missing MP4 indexes and irregular or inconclusive packet timing. Open a row to see its measurements. A pause, restart or reconnect may start a fresh file. Time between files is never counted as a packet gap.
3. In an indexed MP4, choose **定位视频异常** or **定位音频异常** to open the muted frame and waveform view around the packet preceding the first irregular interval. **逐帧看结尾** starts near the earlier track end. A decoder can still reject malformed media. For an interrupted MP4, save a [recovery copy](studio-output.md#查看场次检查录像与恢复) first. For FLV, make an MP4 review copy and inspect that copy. The copy cannot restore lost audio.
4. Use **复制本场检查报告** to copy the completed rows as JSON. A cancelled scan can be copied with `complete: false`. Switching sessions clears the batch and cancels outstanding reads. **检查结构与时间戳** and **选择录像文件检查** provide the same checks for individual files, including moved originals. **复制时间戳报告** copies one inspection.

Inspection is read-only. The operator must request a recovery or remux separately. The ordinary report for an operation that creates a copy describes the source file. Inspect the destination separately to verify its new container. No external decoder, platform connection or audio device is needed to read packet timestamps.

To keep a short passage after reviewing a recording, use [highlight export](recording-highlights.md). The clip starts at an independently decodable picture within the marked range. Check the exported file separately if the source contains timing gaps.

## Check the AAC start of an older MP4

Choose **检查结构与时间戳** in recording history. A legacy MP4 from Orange Streaming can lack an explicit audio start even when all packet timestamps and index entries are valid. If the panel offers a timing upgrade, use **选择目录并另存副本**. Keep enough free space for the entire copy. Check the saved copy against a flash and tone or another known sound. The original stays in place. Earlier versions of the Orange recovery reader may reject the new header.

The [recorder](../crates/program/src/recording/mp4/boxes.rs) treats an incoming AAC access unit as starting on its packet clock. Orange's native encoders handle [encoder delay](parallel-encoding.md#apple-encoder-timing) before dispatch. The MP4 writer marks media time zero, keeps the original packet times and describes a one-packet decoder dependency. The edit has unit rate and spans all subsequent fragments. This follows [Apple's explicit delay signalling](https://developer.apple.com/documentation/quicktime-file-format/using_track_structures_to_represent_encode_delay_explictly) and the [fragmented edit convention](https://www.w3.org/TR/2024/NOTE-mse-byte-stream-format-isobmff-20240718/#initialization-segments). The initial sample table is empty. Each audio fragment maps all its packets to the track's roll description.

The same writer handles new recordings, FLV review copies, highlights and instant replay. External inputs keep the supplied audio timing. This operation cannot infer an upstream capture delay, fix damaged media or make a real microphone line up with a camera.

The [legacy copy path](../crates/program/src/recording/recovery/legacy.rs) handles older Orange fragments only. It rewrites the container metadata and data offsets for complete fragments, streams the original media payloads to a temporary file, rebuilds the seek index and duration, and rechecks the packet timing and counts before publication. Partial tails are excluded. Existing files with the current timing metadata keep the normal recovery path.

### Reproduce the timing upgrade

Run `cargo test --workspace --locked --lib recording::recovery::audio_tests` to check both layouts, broken mappings and truncated inputs. For an independent comparison use a prior Orange worker that produced MP4 without explicit timing. The ignored test generates a separate synthetic file, compares packet hashes, timestamps and flags for both tracks, and reopens the copy for native review.

```powershell
$env:FFMPEG_BIN = (Resolve-Path target/interop/tools/ffmpeg/ffmpeg-9.0.2-essentials_build/bin).Path
$env:ORANGE_TEST_LEGACY_MP4_WORKER = (Resolve-Path target/portable-0.2.186/orange-media-worker.exe).Path
cargo test --workspace --locked --test interop -- legacy_aac_recovery_preserves_every_encoded_packet_and_native_review --ignored --test-threads=1 --nocapture
```

## Reading the measurements

All positions are segment-local. The report uses signed microseconds for presentation positions and the tail difference. The desktop displays clock times and milliseconds.

| Measurement | Meaning |
| --- | --- |
| First picture and final picture end | The minimum presentation timestamp and maximum presentation end, including signed AVC composition offsets. MP4 supplies sample durations. FLV requires an estimate for the final picture. |
| First and last audio | A supported AAC-LC access unit covers 1,024 samples at the configured rate. An MP4 duration stretched across missing audio does not add samples to the last unit. A missing or changing rate makes the audio end unknown. |
| Long interval | Consecutive decode timestamps are at least 100 ms apart for video, or more than one AAC unit plus 2 ms apart for audio. Long holds can be intentional. Duplicate and reversed decode timestamps are counted separately and invalidate that track's end. |
| Tail difference | Audio end minus video end. A negative number means the audio ended first. Review values below −2 ms or above one AAC unit plus 2 ms. This allows for timestamp rounding and encoder padding. |
| Unknown | A missing track, an unreliable clock or an unsupported cadence can leave the tail difference unavailable. Check the file manually. |

The FLV estimate uses 40 ms for 25 fps and 33 or 34 ms intervals for 30 fps. At least three matching intervals must make up 75% or more of all intervals, including a matching last interval. Recovery still works on a structurally usable prefix with unknown timing. MP4 measurements are committed only after the corresponding media box and its sample sizes have passed the existing structural checks. Torn tails do not contribute timestamps.

The clipboard schemas are `orange.recording-timing.v1` and `orange.session-timing.v1`. A session report includes the total number of original segments and one-based rows marked `expired`, `unavailable` or `inspected`. The report omits names, paths, session IDs, raw operating system errors and media data. Timing and packet counts cannot prove audible continuity, lip sync or what a remote viewer received. Follow up with playback and the [Windows operator guide](../packaging/windows/studio.md#检查整场录像).

## Reproduce the checks

The default tests cover synthetic headers, partial tails, signed composition offsets, clock changes, 44.1 kHz audio, timestamp wrap, cancellation and report redaction.

```powershell
cargo test --locked -p orange-program -- recording::recovery::
cargo test --locked -p orange-streaming --bin orange-streaming -- history::
```

For the Windows native checks, use a fresh disposable directory and a verified portable build. Use the same FFmpeg and ffprobe setup as in [recording boundary tests](recording-boundaries.md#local-regression). The rolling test generates a local programme, exercises retention, clicks through the batch controls, copies the report and decodes the final frame window with sound disabled. The interruption test terminates only its own isolated test worker.

```powershell
$env:ORANGE_TEST_MEDIA_WORKER = (Resolve-Path target/portable-0.2.182/orange-media-worker.exe).Path
$env:ORANGE_TEST_PROGRAM_WORKER = $env:ORANGE_TEST_MEDIA_WORKER
$env:ORANGE_OUTPUT_TEST_HOME = (New-Item -ItemType Directory -Path (Join-Path $env:TEMP ([guid]::NewGuid()))).FullName
cargo test --locked -p orange-streaming --bin orange-streaming -- production::tests::docked_recording_and_rolling_retention production::tests::interrupted_studio_history_and_copy --ignored --test-threads=1 --nocapture
cargo test --locked -p orange-media-worker --test interop -- routing::boundary::live_pause_stop_restart routing::boundary::recording_only_scene --ignored --test-threads=1 --nocapture
```

To reproduce the short audio from before the [recording boundary fix](recording-boundaries.md), supply a verified 0.2.116 worker separately. This optional test generates fresh recordings and reads their packets with ffprobe. It also compares the original timeline to an MP4 remux or recovery copy. The normal checks above require only the current build.

```powershell
$env:ORANGE_TEST_PREVIOUS_WORKER = (Resolve-Path target/portable-0.2.116/orange-media-worker.exe).Path
cargo test --locked -p orange-media-worker --test interop -- routing::boundary::legacy_recordings_expose_short_audio --ignored --test-threads=1 --nocapture
```
