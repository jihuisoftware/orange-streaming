# Presenter gestures

Use **形象动作** to acknowledge a viewer, greet a new audience or blink on cue. The action changes the picture while speech, captions and music continue. Try it first in a local recording. A visual-only scene needs neither a speech engine nor a language model.

You can [schedule actions in advance](scripted-gestures.md). A manual action takes priority over any scripted mark that falls within its duration.

## During a show

1. Choose a published presenter or a built-in character. In a scene, add its avatar layer and take the scene live. The Windows room also supports a full-screen presenter. The [Windows guide](../packaging/windows/studio.md#形象动作) follows the Chinese controls.
2. Choose **打招呼**. The result depends on the asset. A layer package may change the character drawing. A 3D animal may move its tail or run an authored animation. A VRM presenter nods. **眨眼** requests a brief blink when supported.
3. Select another action to replace the first, or use **结束动作** to return early to ordinary playback. An action expires on its own. Ending a gesture leaves automatic blinking, dialogue, lip movement and the script in place.
4. Check the programme monitor. Both canvases and any clean recording that includes the presenter use the same live request. Motion, [opacity](live-layers.md), cropping, masks and other layers can obscure the result. A first-frame acknowledgement cannot prove that a viewer saw the action.
5. Human takeover, standby, a change of scene or renderer loss cancels the live action. A new visit requires a new request. An old button press cannot restart an action after handoff. Reopening a local desk on the same active session reads the worker state.

On a scheduled show, open **团队直播中控** as an administrator or operator. Wait for an active full-screen presenter or a ready presenter in the primary scene. The [team controls](../packaging/windows/team-service.md#团队形象动作) use the same actions. If another operator changes the action, refresh before acting. An accepted command and a reported gesture frame represent separate events.

## Character support

The [renderer](../apps/avatar-worker/src/main.rs) announces available actions after loading and validating the character. The controls reflect the frozen asset for this show. There is no universal wave animation.

| Asset | Greeting | Blink |
| --- | --- | --- |
| 2D layer pack | Display the authored greeting layers for 1,200 ms | Use the authored blink layers |
| GLB with direct bindings | Ease into and out of a greeting rotation or morph over a one-second action | Use the bound blink channel |
| GLB with a greeting clip | Sample the named animation at its own elapsed time. Live clips are limited to 120 seconds | Use any bound blink channel |
| VRM 1.0 | Ease a head nod using the validated human rig | Use the available blink expression bindings |

A manual blink lasts 200 ms and follows the existing authored open and closed eye states. An asset without a particular binding omits its button. Older renderers that advertise no gesture capabilities continue ordinary playback. See [character formats](../packaging/windows/character-formats.md#播出中的动作).

## Timing and isolation

The [controller](../apps/media-worker/src/gestures.rs) schedules a gesture on the next programme sample. Its 48 kHz clock drives both the greeting time and duration. An action ends on the first available frame at or after its duration. At 25 fps this can round a 1,292 ms clip up to 1,320 ms. Direct bindings use a smooth ramp of up to 240 ms at each end. The [3D renderer](../crates/avatar/src/scene.rs) recomputes depth for intermediate angles.

A transparent presenter uses a replaceable frame slot. If an old gesture picture arrives late, the compositor can use the neutral frame instead. A frame from before the action cannot count as its first frame. A slow renderer can miss a short gesture. The operator then sees **未收到动作画面**. The programme does not wait for a late pose.

The command revision belongs to one renderer process, scene visit, cover revision and presenter handoff. A change invalidates queued work. The local session journal includes completed, missed, replaced, stopped and interrupted actions under `presenter_gesture`. The record contains the action, revision, requested duration, start sample, first matching submitted frame when available and end sample. It excludes asset paths and transcript text.

The team service checks generation, sender ownership, presenter availability and action revision. A retry with the original request ID returns its existing receipt. No model ticket is issued. Upgrade the desktop, team service, supervisor, media and avatar workers together. The current team service uses [schema 25](team-alerts.md).

## Local regression

Use a Windows x64 development environment with the project FFmpeg tools. The desktop speech fixture needs a local Mandarin voice. The image tests use the included characters, no real devices or public destinations.

```powershell
cargo test --locked --workspace
cargo xtask package-portable
$env:FFMPEG_BIN = (Resolve-Path target/interop/tools/ffmpeg/ffmpeg-9.0.2-essentials_build/bin).Path
$env:ORANGE_TEST_PROGRAM_WORKER = (Resolve-Path target/portable-0.2.178/orange-media-worker.exe).Path
$env:ORANGE_TEST_MEDIA_WORKER = $env:ORANGE_TEST_PROGRAM_WORKER
$env:ORANGE_OUTPUT_TEST_HOME = (New-Item -ItemType Directory -Path (Join-Path $env:TEMP ([guid]::NewGuid()))).FullName
cargo test --locked --workspace --test interop -- gestures::presenter_gestures --ignored --test-threads=1 --nocapture
cargo test --locked --workspace --bin orange-streaming -- presenter_gestures_leave_speech_running_and_expire_on_handoff --ignored --test-threads=1 --nocapture
```

The [output test](../apps/media-worker/tests/interop/gestures.rs) decodes both RTMP receivers and the local MP4. It checks differences in the pixels affected by an authored pose, packet timing, action termination, restart after standby and local journal entries. The [desktop test](../apps/desktop/src/production/tests/host/gestures.rs) drives the actual controls during narration and checks the return from human takeover. The [team programme exercise](team-programme.md) verifies authorisation, duplicate and stale requests, script progress and model allowance. Use an isolated database and packaged workers for that exercise.

Physical device checks, custom production assets, provider playback, long runs and native Mac operation remain separate acceptance tasks.
