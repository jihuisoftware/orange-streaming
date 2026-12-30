# Transition rehearsal

Open the independent studio, expand **录制与推流**, choose **本机场景**, and click **转场预演…**. For a [Windows room](room-switching.md), choose **直播中控 → 场景制作 → 转场预演…**. Rehearsal works before a broadcast and while the local scene programme is running. The panel has no media-worker connection. It changes no output, starts no live input and sends no commands. Existing live and preview devices keep their own lifecycle.

## Try a corner zoom

Choose [a lower corner](corner-zooms.md), pause at half duration and check the full foreground layout in one quarter of each canvas. Use **填入缩放示例** in an empty playlist to rehearse both anchors and directions.

## Try sliding one scene over another

Choose [cover or reveal](slide-transitions.md) in the rehearsal controls. Inspect the stationary layout and moving edge at half duration. Use **填入滑动示例** in an empty playlist to compare opposite directions on the first two saved scenes. The [standalone slide tour](../assets/templates/SlideTour.orange-playlist) works with the initial unmodified layouts.

## Try the color transitions

In an empty **场景轮播** list, choose **填入配色示例**. The studio alternates the first two saved scenes in the room. The first step cuts to scene two. Four 800 ms transitions follow. Each two-second hold starts when the previous transition finishes. Review the actual inputs before running a playlist. The button creates an editable draft. It never starts a capture, recording or broadcast.

The standalone [ColorTour.orange-playlist](../assets/templates/ColorTour.orange-playlist) contains the same sequence for the two original layouts in a fresh room. Importing a file checks its scene fingerprints. The built-in button intentionally adapts the draft to your local layouts.

| Effect | Appearance |
| --- | --- |
| **自选色淡变** | Fade through a solid color. The closest frame at or after the midpoint displays the exact color before encoding. |
| **斜带向右** and **斜带向左** | A leading accent and a wider band sweep diagonally across the picture. The two directions mirror each other. |
| **彩边菱形展开** | A diamond grows from the center with a two-color border. The edges retain a 45-degree slope in each layout. |

Click a color swatch or enter a six-digit sRGB value with an optional `#`. The studio applies a complete value immediately. Incomplete input leaves the last valid color in place. **主色** sets the main band or the solid midpoint. **前缘** sets the leading stripe. **对调** swaps the two. Try **深海** for a dark blue band with a turquoise edge. The two-tone effects also offer **桔橙**, **浆果** and **墨金**.

Editing colors pauses rehearsal at the current frame. At the beginning or end it moves to the middle so you can see the result. Changing a palette in rehearsal leaves live output and the playlist alone until you apply it to a manual setting or a draft step. Review the displayed color codes before confirming. Choose **保存本房间轮播** to retain the playlist.

The [painter](../crates/program/src/scene/transition/motion/bands.rs) computes the moving edges on the shared sample clock. It fills solid spans in place and blends fractional boundary pixels with 1/256-pixel precision. Both canvases use the same colors. The transition does not introduce a second audio path. A playlist with a custom-color effect uses format version 4 and needs Orange Streaming 0.2.168 or later, including inside room packages and backups. Other playlists keep their previous format. The room and scene formats are unchanged.

## Try the original sixteen effects in a fresh room

Save [TransitionTour.orange-playlist](../assets/templates/TransitionTour.orange-playlist) locally. Create a new independent room and keep its two initial scenes unchanged. Before starting any output, open **场景轮播 → 载入轮播设置…** and select the file. Loading it replaces the editable playlist, so use a new room. The file has no media, device bindings, or publishing settings.

In **转场预演…**, load a numbered step to inspect its transition. For an automatic demonstration, start a recording with no destinations and explicitly confirm the playlist. The list alternates full screen and picture-in-picture for one round. The first step cuts to the inset. Subsequent transitions take 800 ms, with a two-second hold between takes. By default the programme stays on the last scene. Stop the recording separately or [choose automatic shutdown](playlist-end.md) when reviewing the list.

The import checks scene fingerprints. If you have edited either scene, use a fresh room or build your own playlist. The preview also offers independent example layouts without importing a file.

## Trying a transition

1. Select an outgoing and incoming layout. You can use saved scenes, two built-in examples, or load an individual playlist step. A step normally uses the preceding scene as its starting point. The first step starts with the editor's selected scene for rehearsal. You can substitute an outgoing layout for that first step.
2. Select an effect and duration. Play, pause, drag the frame slider, step in either direction or loop. The two canvases share one playhead. The studio suppresses the F9 shortcut while rehearsal is visible. Emergency cover remains available.
3. Choose **应用到手动切场** to set the transition for subsequent manual takes in this workspace. This does not change the scene selected in the editor. The same setting is offered when preparing an automatic take. A previously confirmed take keeps its original settings.
4. To edit a playlist instead, load a step and apply to that numbered step. Save the room playlist to retain it. The studio rejects a stale selection, preserves the order and hold rules, and leaves a running or confirmed playlist unchanged.

## Preview inputs

The [preview loader](../apps/desktop/src/production/transition_preview/frames.rs) renders static layouts at one quarter of the selected output dimensions. It reads the room's image library, rasterizes text, and replaces cameras, displays, windows and avatars with colored placeholders. It ignores audio-only layers. The preview is silent.

Visible MP4 layers normally use a green placeholder. Enable **读取本地视频首帧** to open the checked local video track and show the first picture of its [selected range](media-trim.md). The loader shares a poster only when both the video and range match. A long file can take time to verify. A missing or modified asset produces an error. Turn off video posters to continue experimenting with the layout. Closing the window clears the choice. A late image cannot replace a newer selection.

## Timing and compatibility

| Effect | Visual behavior |
|---|---|
| Cut | An instantaneous switch. Rehearsal exposes the two endpoints for inspection. |
| Dissolve | Linear blend of the two composited frames. |
| Fade through black or white | The solid midpoint lands on an actual output frame. |
| Wipe left, right, up or down | A linear edge reveals the incoming image without translating it. |
| Push left, right, up or down | Both images translate in the chosen direction and ease in and out. |
| Split open or close | A centered vertical band expands, or two outer edges move inward. |
| Iris open or close | A circle expands or contracts in canvas pixels and retains its shape in either orientation. |

The [shared painter](../crates/program/src/scene/transition.rs) uses 48 kHz programme samples. Timed effects support 120 to 2,000 ms in 40 ms increments. At 25 fps a frame spans 1,920 samples. At 30 fps a frame spans 1,600 samples. For a 520 ms transition the first fully incoming endpoint is frame 13 or frame 16 respectively, counting from frame zero. Rehearsal loops add a short viewing hold after the endpoint. Live playback has no extra hold.

The [spatial effects](../crates/program/src/scene/transition/motion.rs) process complete rows or contiguous spans in place. Push, split and iris effects use smoothstep for motion. Media audio retains the sample-by-sample linear crossfade, so a shared signal stays at unity gain. The live microphone, system sound and host voice retain their existing routing.

Existing cut, dissolve, black fade and horizontal wipe settings retain their wire names. Playlists using the eleven additional effects need version 0.2.101 or later, including when carried by a room package or backup. A room can still be exported without its playlist for an older recipient.

## Local regression checks

```sh
cargo test --workspace --locked --lib -- scene::transition::
cargo test --workspace --locked --bin orange-streaming -- relay::transitions:: production::transition_preview:: production::playlist:: scene_studio::transfer::tests::playlist::
```

For the optional synthetic MP4 and dual-output tests on Windows, use the packaged media worker and a local FFmpeg installation. The two listeners run on loopback. No platform accounts, cameras or microphones are needed.

```powershell
$env:FFMPEG_BIN = (Resolve-Path -LiteralPath target/interop/tools/ffmpeg/ffmpeg-9.0.2-essentials_build/bin).Path
$env:ORANGE_TEST_PROGRAM_WORKER = (Resolve-Path -LiteralPath target/portable-0.2.183/orange-media-worker.exe).Path
cargo test --workspace --locked --bin orange-streaming -- production::transition_preview:: --include-ignored --test-threads=1
cargo test --workspace --locked --test interop -- transitions:: --ignored --nocapture --test-threads=1
```

For the built-in demo, use the following additional commands in the same PowerShell session. Use a fresh temporary profile in a dedicated shell. The test writes recordings to that profile.

```powershell
$env:ORANGE_TEST_MEDIA_WORKER = $env:ORANGE_TEST_PROGRAM_WORKER
$env:ORANGE_OUTPUT_TEST_HOME = (New-Item -ItemType Directory -Path (Join-Path $env:TEMP ([guid]::NewGuid().ToString()))).FullName
$env:LOCALAPPDATA = $env:ORANGE_OUTPUT_TEST_HOME
cargo test --workspace --locked --bin orange-streaming -- color_tour_requires_confirmation --ignored --nocapture --test-threads=1
```

The color exercise checks both 25 and 30 fps. It verifies the palette in every transition, including the leading stripe, and confirms that changing only the palette cannot replace a pending take. The [studio exercise](../apps/desktop/src/production/tests/rotation.rs) drives the five-step demo by pointer and checks the saved colors, confirmation, recording and event timestamps.

The integration fixture alternates colored scenes and synthetic tones. It samples both axes on every transition frame, skips cells intersecting moving boundaries, checks that the recording and portrait output have matching video payloads, and measures separate and shared tones at three points per effect. These checks cover rendering and routing. They do not demonstrate real channel playback.
