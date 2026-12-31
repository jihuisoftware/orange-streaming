# Live output monitoring

Use the operator monitor to check the public picture, the recording and the audio you intend to send to each output. The independent studio and classic Windows rooms support these controls for locally generated shows. See the [Windows steps](../packaging/windows/studio.md#对比推流和录像).

[Live media fades](live-media-fades.md) can change the media contribution to each mix. A monitor-only reduction leaves the stream and recording taps at their respective levels.

## Thumbnail and sound isolation

The media worker creates a JPEG only on demand. When a programme preview and several listening routes need the same rendered buffer on one tick, they can reuse its compressed picture. Each mix retains its own audio samples and timestamps. A separately composed clean picture uses a separate JPEG. A new tick cannot reuse the previous tick's thumbnail.

A request for one orientation renews that orientation's two-second preview window. An unspecified request covers both for compatibility. The [Windows room overview](room-multiview.md#protect-a-clean-only-layout) has its own lower-rate request. It cannot activate or read a clean-only canvas. Use the full room desk if you intend to inspect that recording.

## Compare both pictures silently

1. Prepare a scene with an overlay and choose [clean recording](clean-recording.md) for a canvas also configured to publish. Start the show and wait for the recording to enter its writing state.
2. Open **节目监看** in the independent studio or **直播中控** in a Windows room. Select the recording orientation, close speaker playback and check **对比推流和净版录像**.
3. The left picture shows the publishing composition. The right shows the clean recording composition. Each pair comes from a single programme sample. If a fresh matching pair is unavailable, wait for the next update.
4. Inspect areas behind titles and graphics, check the required attribution, and verify sensitive content is excluded using [source masks](source-masks.md). If you capture your display, keep the operator views outside the area being shared.

This compares the media worker's live encoder inputs. **对比净版录像** in the scene editor instead previews the draft. To check an encoded result, review the actual recording and verify the public stream from the platform's viewer.

Use [live programme masks](output-masks.md) for a fixed region on a running output. Verify it in both views, especially after a scene change.

## Listen to one mix

Wear headphones, select the intended playback device and check the level before enabling sound. The source selector is local to the controller. It does not change which tracks are sent to the stream, file or monitor bus.

| Selection | Audio | Picture while listening |
| --- | --- | --- |
| **监听列** | The monitor column in the mixer, including any solo settings | Programme view for the selected orientation |
| **推流混音** | The stream mix before compression | Publishing picture for that orientation |
| **录像混音** | The recording mix before compression | The clean picture if selected for this run, otherwise the normal recording picture |

- Choose a source and click **开启节目监听**. When the output clock is ready, the picture follows the local playback position. Changing sources stops playback. Start it again explicitly after checking the selected source.
- Stream monitoring requires a configured destination on that canvas. It can audition a deferred or temporarily disconnected route. Listening does not connect a publisher.
- Recording monitoring requires an active writer on that canvas. The recording may contain private sound or footage hidden from viewers. A pause, stop, failed writer or new recording invalidates the old subscription. After recording resumes, select **录像混音** again.
- Speaker playback closes the side-by-side view. Close playback to request a new pair. A recording-only canvas already shows its recording picture and has no second picture to compare.
- Local gain, mute and the studio's mute-during-question option continue to affect playback only. The Windows playback endpoint cannot be the same device used for system audio capture. Close monitoring before changing the captured system device.

External RTMP passthrough keeps its original media. It does not offer these decoded views. Older clients and workers keep their existing monitor-column behaviour.

## Timing and isolation

A session-bound local request selects one mix. The worker acknowledges the exact source and orientation. A recording request additionally names its recording run and monitor epoch. A discontinuity retires that epoch. The client checks the response before delivering PCM to the playback device. It rejects an absent or different selection when requesting a non-default mix.

The three buses use the same 48 kHz programme clock. The worker forms 1,920-sample blocks at both 25 and 30 fps. Each block represents 40 ms. Images in the listening channel accompany alternating blocks and use the matching bus's picture. A new recording epoch silences any incomplete block left from its predecessor. The existing limit of two simultaneous local listeners covers all buses together.

The silent comparison is requested separately. The worker keeps a short-lived, replaceable clean thumbnail and only returns it for an authenticated request matching the current recording. Public-only snapshots, supervisor previews and history exports omit this additional picture. A delayed or mismatched picture is discarded. These operations do not allocate another video encoder or open another capture endpoint.

## Local regression

The following fixtures use generated tones, temporary profiles, loopback RTMP and a simulated speaker clock. They do not open a real sound device.

```powershell
cargo test --locked --workspace -- monitor_routes
cargo xtask package-portable
$env:FFMPEG_BIN = (Resolve-Path target/interop/tools/ffmpeg/ffmpeg-9.0.2-essentials_build/bin).Path
$env:ORANGE_TEST_PROGRAM_WORKER = (Resolve-Path target/portable-0.2.182/orange-media-worker.exe).Path
$env:ORANGE_TEST_MEDIA_WORKER = $env:ORANGE_TEST_PROGRAM_WORKER
$env:ORANGE_OUTPUT_TEST_HOME = (New-Item -ItemType Directory -Path (Join-Path $env:TEMP ([guid]::NewGuid()))).FullName
cargo test --locked --workspace --test interop -- routing::taps:: --ignored --test-threads=1 --nocapture
cargo test --locked --workspace --bin orange-streaming -- monitor_routes_compare_clean_output_and_explicitly_switch_local_playback --ignored --test-threads=1 --nocapture
```

The [worker tests](../apps/media-worker/tests/interop/taps.rs) route 500 Hz to the network, 1,000 Hz to the recording and 1,500 Hz to the monitor. They inspect authenticated PCM and JPEG blocks, check actual decoded files and the received stream, exercise the listener limit, and reject stale requests after pause and restart. A portrait trial checks a cut, a custom standby picture and the return to programme. The [desktop test](../apps/desktop/src/production/tests/listening.rs) checks source selection, local playback timing and disconnection without changing mixer routes.

Physical device latency and echo, real account playback, sustained load and native macOS execution remain separate acceptance checks.
