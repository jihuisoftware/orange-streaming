# Clean recording for local scenes

Use a clean recording when viewers need graphics that would get in the way of editing the footage later. The stream can show an announcement, a poll and presenter captions while the recording keeps the underlying video. The choice is off by default. See the [Windows operator guide](../packaging/windows/studio.md#净版录像).

## Prepare and review

1. In the independent studio or a classic Windows room, use a local scene. Select a visual layer and check **净版录像隐藏** to mark it for exclusion. This mark is saved with the scene and its [layout template](asset-free-layouts.md).
2. Use **对比净版录像** in the scene editor. The left picture is the ordinary draft. The right picture uses the same sampled sources without the marked layers. Check both orientations and every scene that may appear during the show. The comparison is local and does not start a recording or change the scene.
3. Choose a recording folder, canvas and format. Enable **净版录像** before starting the show. Inspect the output check and confirm the settings. The choice applies to the current session, including later takes, replay saves, pauses, background handoff and any restarts of the recording. A subsequent session starts with ordinary recording.
4. With both streaming and recording on one canvas, the programme monitor initially shows the public composition. [Compare both pictures or listen to the recording mix](output-monitoring.md) while the file is being written. A recording-only canvas shows the clean composition. Check a short local file to verify the result on the intended machine.

**Removing an overlay can expose the source underneath.** For information that must never appear, apply [source masks](source-masks.md) directly and inspect the clean view. An opaque title or a decorative panel is not a privacy control. Scene packages can still contain original, unmasked files.

## What appears in the recording

[Live layer adjustments](live-layers.md) affect the included layers on the recording canvas. A marked overlay stays out of the clean file at every level.

| Element | Clean picture |
| --- | --- |
| Text, ticker, image, slideshow, timer, shape, avatar, test source, camera, screen or video | Present unless marked for exclusion |
| Manually updated text and live slide changes | Follow the same marked layer |
| Embedded video text and attached SRT cues | Follow the video layer |
| Live information cards, card decks, polls, presenter captions and product headings | Omitted automatically |
| Source masks inherited from another layer | Preserved even if the other layer is excluded |
| [Opening masks](opening-masks.md) and [live programme masks](output-masks.md) | Preserved at the same coordinates on this canvas |
| Required model attribution | Preserved |
| Emergency slate or standby scene | Shown in full in both outputs, including any marked backup layers |
| Microphone, loopback, video audio and presenter speech | Follow the recording mix independently of visual settings |

**Check the recording audio separately.** Hiding a character can leave its voice in the file. A hidden [spoken card](card-narration.md) can also remain audible. Hiding a video can leave its soundtrack. [Instant replay](instant-replay.md) uses the picture and audio of the recording. Ordinary recordings continue to include live graphics and every visible layer.

In the 0.2.190 preview, check **开场声音去向** before recording. **隐藏画面仍有音轨** lists video layers by number. **隐藏角色仍有声音** identifies an output where a presenter can speak without appearing. Disable the corresponding recording send if the clean file should omit the sound. Review both layouts again after a scene change.

A [delayed replay](replay-postroll.md) also includes the recording-only audio and clean video arriving after the request. Check the entire clip before sharing.

## Routing and compatibility

The portable layer flag is `overlay`. The session option is `recording.clean`. Both default to false and are omitted from legacy-compatible JSON when false. Selecting clean recording reserves the chosen orientation for the session. Starting another recording in that session requires the same view and canvas. Choose a new directory when required by disk recovery. To change the view or orientation, start a new session.

The local worker checks encoder capacity before launch. If the chosen recording canvas also has a configured publisher, including a deferred publisher, the worker opens a separate system-default H.264 encoder for the recording at the same resolution, frame rate and target bitrate. Other publishers on that canvas continue to share the programme encoder. With a recording-only canvas, it uses one encoder for that canvas. Check frame times on your target hardware, especially with a second orientation.

The compositor reuses the programme's decoded frames, current page, text, timer, keyframe positions and privacy masks. It recomposes the regions under excluded layers using those same samples, then applies the same transition timing. The private video branch has separate AVC headers and goes to the existing recorder and replay buffer. The public encoder never substitutes its frames for a failed private encoder. A private video encoding failure stops recording and requires a fresh session for a new clean recording. Check the status and the last segment in **场次与录像**.

Use matching builds to move a scene that contains marked layers. The recording choice is local to the operator. External RTMP passthrough, full-screen character mode, the standalone test-pattern mode and supervised team jobs do not offer this choice. A test pattern or a presenter inside a scene can participate as a layer.

## Local regression

Use the packaged Windows workers, FFmpeg and a temporary directory. The presenter check requires the local Windows Mandarin speech service. All generated streaming targets are loopback receivers.

```powershell
cargo test --locked --workspace -- clean_view
cargo xtask package-portable
$env:FFMPEG_BIN = (Resolve-Path target/interop/tools/ffmpeg/ffmpeg-9.0.2-essentials_build/bin).Path
$env:ORANGE_TEST_PROGRAM_WORKER = (Resolve-Path target/portable-0.2.182/orange-media-worker.exe).Path
$env:ORANGE_TEST_MEDIA_WORKER = $env:ORANGE_TEST_PROGRAM_WORKER
$env:ORANGE_OUTPUT_TEST_HOME = (New-Item -ItemType Directory -Path (Join-Path $env:TEMP ([guid]::NewGuid()))).FullName
cargo test --locked --workspace --test interop -- clean:: --ignored --test-threads=1 --nocapture
cargo test --locked --workspace --bin orange-streaming -- clean_view_recording_only_reopens_with_the_same_private_picture --ignored --test-threads=1 --nocapture
```

The [media worker trials](../apps/media-worker/tests/interop/clean.rs) compare the decoded public and recorded colours, verify an exclusion and a live card, switch scenes through a dissolve, enter and exit standby, save a replay and restart recording. They check that a private test tone stays out of the public audio. A separate VRM trial measures the product heading, speech panel, actor and required credit. The [studio trial](../apps/desktop/src/production/tests/clean.rs) checks the recording-only case and reattachment. These tests leave physical capture, public channels, driver limits, long runs and native Mac execution for separate acceptance.
