# Recovery when a video encoder stops responding

A generated programme can publish landscape and portrait and record a clean view without overlays. If one encoder stalls, watch the output named in the toolbar. The same canvas can have separate programme and clean recording encoders. The detail panel shows the current interruption, total incidents and skipped frames. History and the session export distinguish the affected roles.

## During a show

1. Check the named output in the live controls. An interruption can be limited to one orientation or to a clean recording. Check the actual platform player separately.
2. Keep healthy destinations running. The worker waits for a keyframe from the current programme and sends fresh AVC configuration before that frame. A local encoder error triggers another attempt to open it. The connection can still fail independently if the destination times out.
3. If the affected picture is being recorded, the recorder closes the current part and waits for a fresh keyframe to start the next one. Check the file list afterwards. The skipped interval cannot be recovered. A separate clean feed never substitutes public pixels.
4. Emergency cover still replaces the picture. A public output with a pending interruption can delay confirmation until delivery resumes. Never infer that all outputs have switched from just one preview. If a codec remains stuck or its thread exits, plan a controlled stop and check the device before restarting.

## Scope and timing

A new subscriber to a [prepared moving opening](static-encoding.md#joining-a-prepared-moving-opening) can wait for the next independently coded picture. Existing viewers and recordings continue along the verified sequence. The extra entry point applies only to matching prepared cycles. It cannot repair a late submission on live camera or movie footage.

A Mac encoder returning from [static picture reuse](static-encoding.md) must produce a fresh keyframe. A missing IDR enters the ordinary encoder recovery path. A request discarded at the shared deadline cannot satisfy a later tick.

Sessions with more than one encoded picture run the native video encoders on their own threads. Multiple publishers of one identical picture share the same encoder. A single software picture still uses the direct path. Existing Windows hardware scheduling stays in place. External compressed RTMP relay does not enter this encoder path.

Open **逐帧耗时** to check a concurrent software output. The slowest returned picture shows its programme timestamp and two durations from the same request. **调度** measures submission to pickup by the encoder thread. **编码** includes colour conversion and the codec call. Both are elapsed times, so operating system scheduling can affect either one. They exclude waiting for the programme thread to collect a finished result.

Concurrent Mac outputs can [reuse exact one-second cycles](static-encoding.md). The programme thread verifies all pixels at the current phase. A local match counts once toward completed pictures. It has zero dispatch time and its encoding time measures reconstruction and comparison. Every native submission still uses the shared deadline.

When a timed-out call finally returns, **上次迟到** shows that picture's timing. The worker still discards the expired picture. A single slow call can skip multiple programme frames. An unresponsive call has no return timestamp yet. Check **跳过** and **中断** alongside the late count. Hardware and single-picture direct encoders retain their existing reports.

The programme thread submits at most one outstanding picture per encoder. It gives all video results together a 55 ms wait budget per tick. This limits waiting for codec replies. Scheduling delays, composition, packet handling and other work can still lengthen a frame. The time budget does not guarantee 25 or 30 fps.

When a reply misses the deadline, subsequent ticks poll the outstanding operation without waiting for it. The worker discards the old result even if it is a keyframe. It accepts a replacement only when the picture belongs to the current tick and begins a new independently decodable interval. The stalled feed skips the corresponding audio. A returned codec error causes the owning thread to release and reopen the codec with backoff from 200 ms to four seconds. A call that never returns does not create more threads or an unbounded frame queue.

## Local regression on Windows

Set `FFMPEG_BIN` to a directory containing FFmpeg and FFprobe. Run each receiver test in its own process because each session owns the worker's process-wide monitor. Fault injection exists only in the test binary. It requires no camera, account or hardware encoder.

```powershell
cargo test --locked --workspace --bin orange-media-worker -- native::parallel:: native::isolated::
cargo test --locked --workspace --bin orange-media-worker -- late_clean_and_portrait_encoders_do_not_stop_the_other_feeds --ignored --test-threads=1 --nocapture
cargo test --locked --workspace --bin orange-media-worker -- primary_codec_loss_resumes_shared_recording_without_interrupting_portrait --ignored --test-threads=1 --nocapture
```

The 540p25 test delays the private clean encoder, forces an error, then interrupts portrait three times. It checks fresh covered frames after standby, a continuous landscape feed and the absence of a red public overlay in every decoded clean part. The 540p30 test interrupts the first encoder twice, records its landscape picture and checks uninterrupted portrait. Both tests use native encoders and local RTMP listeners, validate packet times, decode completed files, check reconnection counts and inspect sender write gaps. Real platforms, storage devices, driver faults and macOS execution require separate trials.
