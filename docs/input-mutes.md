# Lock live audio inputs

Orange Streaming 0.2.155 can keep a programme microphone or system feed silent while the picture, scene audio and presenter continue. The same lock covers all stream destinations, recording and the programme monitor. The locks belong to the running media process. They survive a controller reconnect, a device change and a return from standby.

The independent studio (0.2.156) and Windows room broadcasts (0.2.157) also apply both locks when an operator [asks the presenter a voice question](voice-input.md). A temporary guard prevents either release during the gesture. When the guard ends, both inputs stay muted until individually released.

For a short live contribution, use a [timed microphone release](timed-microphone.md). It restores the lock in the media worker even if the desk disconnects. A [signal interruption](timed-microphone.md#recovering-from-an-audio-interruption) also ends the temporary release, including an interruption on the same shared device.

For protection from the first audio block, set [opening inputs](opening-inputs.md) before the local scene check. The review shows which sources can reach each bus with the locks applied.

## Use the controls

1. Start a local scene production. In the independent studio, press **F3** with the window focused, even with the output panel closed. This requests a mute for both inputs. Repeating the key never unlocks them. You can also use the buttons in the studio or the Windows room mixer. The individual buttons let you mute just the microphone or just the system feed.
2. Wait for **已锁定静音** and check the programme time. A pending change is still waiting for the mixer. The displayed time identifies a mixed block at 48 kHz. There may be buffered audio downstream. If the picture or the entire programme must be covered, use **F6** and check standby status.
3. When the programme is live and stable, choose **解除麦克风静音锁…** or **解除系统声静音锁…**. Review the gain and selected sends and confirm that input alone. Use **保持锁定** or Escape to cancel. During standby the operator can mute additional inputs. Releases require a return to primary first.
4. Review **输入静音锁** entries in session history. The diagnostic export includes the affected input, outcome, programme sample, lock revision and resulting pair of locks.

The lock affects the live mix. A connected device continues capturing and can appear on an input meter. Disconnect it to stop its programme capture. Editor playback and voice questions have separate controls. Muting programme inputs does not prevent other applications from using the same devices. An unlocked source still follows the original fader, master mute and sends. A new production starts without these temporary locks. External RTMP relays use the upstream mix.

## Timing and control

The [shared controller](../crates/program/src/mix/input_mute.rs) combines pending mute requests. A mute can supersede an uncommitted release. The independent desk uses a separate mute slot and wakes the control loop so that an editor command backlog cannot fill that slot. The button state comes from the worker.

The [mixer](../apps/media-worker/src/mixer/mutes.rs) checks the current standby revision, lock revision and applied mix version again before consuming an audio block. A release requires a recent reading, a live primary frame and no pending input replacement. A changed mix, a cover, an expired release or an outdated selection leaves the input locked. An input mute also disables that source's routes in the effective mix. This discards delayed samples and masks audio queued before release. Editable faders, send choices and capture bindings remain unchanged.

The [desktop](../apps/desktop/src/production/input_mute.rs) binds the confirmation to a session and clears it on a changed mix, lock or standby generation. An older worker without the status does not offer these controls. The shortcut is local to the independent studio. Team service and room formats are unchanged.

## Local regression

Run in PowerShell from the Rust workspace. Use FFmpeg and FFprobe from one directory. The two optional Windows exercises use loopback receivers and generated signals. No physical microphone or platform account is required.

```powershell
cargo test --locked --workspace -q -- input_mute
cargo xtask package-portable
$env:FFMPEG_BIN = (Resolve-Path target/interop/tools/ffmpeg/ffmpeg-9.0.2-essentials_build/bin).Path
$env:ORANGE_TEST_PROGRAM_WORKER = (Resolve-Path target/portable-0.2.182/orange-media-worker.exe).Path
$env:ORANGE_TEST_MEDIA_WORKER = $env:ORANGE_TEST_PROGRAM_WORKER
$env:ORANGE_TEST_NATIVE_EVIDENCE = (New-Item -ItemType Directory -Path (Join-Path $env:TEMP ([guid]::NewGuid()))).FullName
$env:ORANGE_OUTPUT_TEST_HOME = (New-Item -ItemType Directory -Path (Join-Path $env:TEMP ([guid]::NewGuid()))).FullName
cargo test --locked --workspace --bin orange-media-worker -- switch_live_inputs_without_crossing_buses --ignored --test-threads=1 --nocapture
cargo test --locked --workspace --bin orange-streaming -- input_mute_buttons_and_shortcut_preserve_media_and_reattach --ignored --test-threads=1 --nocapture
```

The [input switching fixture](../apps/media-worker/src/recording/tests/pressure/inputs.rs) opens synthetic capture subscriptions through the packaged helper. It sends the microphone to the two public outputs and system sound to the MP4. At 16 programme marks it measures the decoded peak over 600 ms beginning 200 ms after the mark. This checks the steady levels, device replacement and input separation. Those windows do not measure end-to-end mute latency.

The [desktop fixture](../apps/desktop/src/production/tests/media_fade/input_mute.rs) operates the real controls against the packaged media worker at 25 and 30 fps. The only audio is a generated 750 Hz WAV. It checks the bed on both receivers, in the MP4 and in the software monitor around each of five lock changes. It also checks cancellation, stale releases, standby, reattachment, stream continuity and the exported events. Separate router tests exercise delayed and queued signal isolation. Physical endpoint latency, acoustic feedback and remote playback need independent trials.

[Windows guide](../packaging/windows/studio.md#锁定麦克风和系统声) · [Audio mixer](sound-desk.md) · [Measurements](progress.md)
