# Live layer controls

During a local scene broadcast, open **现场图层** in the independent studio or the Windows room. The [operator guide](../packaging/windows/studio.md#现场图层) follows the Chinese controls. A local recording is enough to try them.

[Presenter gestures](presenter-gestures.md) follow the same layer visibility. An action can run while the presenter is faded out.

To move or resize a picture independently on landscape and portrait outputs, use [live placement](live-placement.md). For one coordinated change, use the [strength controls in the layout review](live-placement.md#move-and-fade-on-the-same-frame). A later independent strength change will keep its own targets if the layout is undone.

## Fade two layers together

For example, a landscape presentation has a large title. A portrait feed uses the same title in a smaller region. To clear the landscape title, dim the portrait title and bring in an inset on both outputs, follow these steps.

1. Start the scene with an unlocked title and inset. Select **两幅隐藏** for the inset, choose **立即调整**, review and confirm. This prepares the example on the current programme. Use a rehearsal recording for setup.
2. On the title row select **隐藏** under 横屏 and **减半** under 竖屏. On the inset select **两幅还原**. Set the duration to **600 ms**. All targets are still local to the panel.
3. Choose **核对图层调整…**. Check the layer numbers, canvas names and targets. Inspect the content underneath before making a layer transparent. Choose **返回图层设置** and **放弃本次修改** to abandon the draft.
4. Choose **确认调整播出图层**. The group starts on one programme sample. Check the [live outputs](output-monitoring.md), including any clean recording. Unchanged layers continue along their existing fades.
5. To reverse the group, select **撤回上次调整**, choose a duration and confirm again. This recalls the targets immediately before the last applied group. During a fade the current picture can be between those targets. **恢复全部强度** stages 100% for every eligible picture.

## Scope and safety

- Each percentage scales that canvas's authored opacity, motion and media fades. A static 80% image at 50% strength has 40% effective opacity. A value of 100% restores the authored result. A value of 0% hides the picture and any subtitles attached to that layer.
- Only unlocked visual layers on active canvases with visible layouts and positive base opacity are eligible. Source state still applies. A title hidden by [live text controls](live-text.md), an expired timer or a finished slideshow cannot be revealed by increasing strength.
- A layer marked for exclusion stays out of the [clean view](clean-recording.md). On a canvas used only for clean recording, its control is omitted. Separate programme cards, presenter captions, required credits and emergency cover keep their own rules.
- **A hidden layer can still be heard.** Input capture, playback, mixing, timers and automatic actions continue. Use the [sound desk](sound-desk.md) to change audio. Reducing a layer can expose content below it. Apply [source masks](source-masks.md) to sensitive material before broadcast.
- A new scene visit starts at full strength, even on a return to the same scene. The live worker keeps applied levels and one previous group during a background handoff. The saved scene, portable file, editor preview and preloaded successor stay unchanged.

## Timing and history

The duration is 0 to 5,000 ms, with a 300 ms default. Zero takes effect on the next eligible programme frame. A fade is linear on the 48 kHz scene clock. Interrupting it starts from its value at that sample. An outgoing layer continues to fade during a dissolve.

The desktop binds each review to the session, scene visit, standby revision and layer adjustment revision. The worker validates the entire request before queuing it. A stale request or a batch containing even one ineligible canvas fails together. A standby change before application cancels the queued group. Wait for the picture and the applied receipt before relying on a change.

The scene snapshot's `layer_mix` includes the pending flag, current rows, previous targets and most recent receipt. Current strength uses hundredths of a percent. Targets and authored opacity use whole percentages. The session export records `layer_mix` with the visit, revision, sample, duration, outcome and numeric layer targets. It omits paths, digests and source text from the adjustment event.

## Local regression

Use Windows x64 with the project FFmpeg test tools. Both network receivers bind to loopback. Use a fresh test profile for the desktop run.

```powershell
cargo test --locked --workspace -- layer_mix
cargo xtask package-portable
$env:FFMPEG_BIN = (Resolve-Path target/interop/tools/ffmpeg/ffmpeg-9.0.2-essentials_build/bin).Path
$env:ORANGE_TEST_PROGRAM_WORKER = (Resolve-Path target/portable-0.2.182/orange-media-worker.exe).Path
$env:ORANGE_TEST_MEDIA_WORKER = $env:ORANGE_TEST_PROGRAM_WORKER
$env:ORANGE_OUTPUT_TEST_HOME = (New-Item -ItemType Directory -Path (Join-Path $env:TEMP ([guid]::NewGuid()))).FullName
cargo test --locked --workspace --test interop -- layer_mix:: --ignored --test-threads=1 --nocapture
cargo test --locked --workspace --bin orange-streaming -- layer_mix_panel_applies_only_on_confirmation_and_reverses_after_background_handoff --ignored --test-threads=1 --nocapture
```

The [worker test](../apps/media-worker/tests/interop/layer_mix.rs) decodes both RTMP receivers and the clean MP4 at 25 and 30 fps. It compares an image, its source mask, an excluded overlay and a locked patch against expected colours for every frame. It checks AAC packet timing, a repeating test tone, interrupted fades, a dissolve, scene re-entry and exported receipts. The [desktop test](../apps/desktop/src/production/tests/scene_levels.rs) exercises cancellation, confirmation, handoff and reversal.

The [presenter test](../apps/media-worker/tests/interop/presenter_levels.rs) alternates which canvas hides the presenter. It checks 2D, GLB and VRM in a portrait RTMP stream and a landscape clean recording, monitors the renderer process and animation clock, and looks for the VRM credit at native resolution while the character is hidden. Both packaged workers must be in the same directory.

Real capture devices, public accounts, sustained load and native Mac runs remain separate acceptance work.
