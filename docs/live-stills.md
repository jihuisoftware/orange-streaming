# Save a full-size programme still

Capture a cover image or check the details of a live layout without starting another camera, editing the scene or interrupting the show. The desk can save a local PNG even when the programme has no recording.

## At the desk

1. Start a local programme in the independent studio or a Windows room. Look near the programme monitor. Choose **截取横屏原帧** or **截取竖屏原帧**. The choice is independent of the current monitor and listener selection. Only available programme canvases have buttons.
2. Inspect the frozen image, programme time and pixel dimensions. The worker takes a new frame on the programme clock. It can be later than the monitor thumbnail you saw when you clicked. Hover over the review to enlarge details. The programme continues behind the review.
3. Verify names, comments, screen content, captions and other personal information. Choose **另存节目截图 PNG…** and a new local filename. The result uses the canvas resolution, up to 1920 × 1080 or 1080 × 1920. Saving a second copy requires another name. No files are uploaded.
4. Choose **关闭节目截图** to discard the review. You can now capture another frame. For an earlier moment, open a completed recording and use [frame alignment and still export](recording-stills.md).

## Which picture is saved

- The image comes from the programme compositor before video encoding. It includes visible masks, cards, captions, credits and transitions as rendered on that frame. It contains no sound, desk controls or monitor decorations. A still cannot verify a platform's encoded picture or delivery.
- If a stream and a [clean recording](clean-recording.md) share a canvas, the still uses the stream layout, even during side-by-side comparison. A canvas dedicated to a clean recording has no live still button. A normal recording-only canvas does.
- Local scenes, full-screen presenters and test patterns use the same capture path. External RTMP passthrough has encoded packets only. Draft previews, supervised team outputs and remote monitoring have no live still command.
- Standby, a pending capture cover, changed privacy settings or another session can invalidate a review. Close sensitive pictures before sharing the desk. Changes to a scene do not redact a still already captured. A save already confirmed can complete.

## Isolation and verification

The [local worker](../apps/media-worker/src/listen/still.rs) accepts one authenticated request at a time. It checks the session, canvas, standby revision and capture protection before requesting and before delivering the frame. A programme tick copies the fully painted image into a preallocated buffer. It never waits for a receiver, the PNG encoder or disk access. Separate two-second deadlines bound waiting for the picture and writing to the controller. The [desk](../apps/desktop/src/production/monitor/still.rs) checks the header and payload and keeps the picture in memory. Only the desk handles filenames. PNG publication uses the same temporary file and no-overwrite operation as archived stills.

To repeat the local tests, use a disposable PowerShell session and matching worker. The Windows room test also requires Windows. The studio tests use a private profile and two FFmpeg receivers on loopback.

```powershell
cargo test --locked --workspace -- listen::still monitor::still recording_still_keeps_pixels
$env:FFMPEG_BIN = (Resolve-Path target/interop/tools/ffmpeg/ffmpeg-9.0.2-essentials_build/bin).Path
$env:ORANGE_TEST_MEDIA_WORKER = (Resolve-Path target/portable-0.2.188-live-stills/orange-media-worker.exe).Path
$env:ORANGE_OUTPUT_TEST_HOME = (New-Item -ItemType Directory -Path (Join-Path $env:TEMP ([guid]::NewGuid().ToString()))).FullName
$env:LOCALAPPDATA = $env:ORANGE_OUTPUT_TEST_HOME
cargo test --locked -p orange-streaming --bin orange-streaming -- --ignored --nocapture --test-threads=1 live_stills_ clean_view_recording_only_reopens_with_the_same_private_picture
```

The [studio test](../apps/desktop/src/production/tests/clean/replay/stills.rs) checks every PNG pixel against a red overlay, decodes both receivers and verifies the green recording underneath at 25 and 30 fps. A separate recording-only pass checks every pixel along a quarter-width mask on 540p landscape and 1080p portrait canvases. It leaves the first review open, applies the mask, requests a fresh image and checks that old requests and new standby requests are denied. The [Windows room test](../apps/desktop/src/relay/switching/tests/stills.rs) saves the landscape frame during ordinary recording and requests the missing portrait canvas. The tests drive the capture buttons and supply a test path in place of the system dialog.
