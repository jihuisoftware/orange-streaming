# Change scene and mix together

Use a linked take in the independent studio or a local Windows scene room. A single confirmation takes the preloaded picture and recalls one of the two [mix memories](mix-memories.md). The stream, recording and monitor use their respective new routes from the start of the transition.

For a later switch, [schedule a scene with its mix](automatic-mix.md). The worker can execute the reviewed take with the desk disconnected.

## Rehearse with a local recording

1. Prepare two scenes with a repeating clip. Start a local scene recording. Open **本场混音记忆** and save the current mix to A.
2. Lower the programme fader, check the sends for the three buses, then apply the mix. Wait for it to take effect and save B. Use the live monitor to check the recording bus.
3. Select the other scene for preview. Choose a cut or transition, then **预载预览素材**. Wait for the asset check. A linked button appears for each saved mix that differs from the applied mix.
4. Choose **切场并调用混音 A…**. Review the incoming scene, effect, send matrix, faders and processing changes. A recall can make previously private sound public. For a [fader change](mix-memories.md#fade-between-two-mixes) that lasts as long as the visual effect, choose **与转场等长**. Use **取消联动** or Escape to leave the programme alone. F9 cannot confirm this operation.
5. Choose **确认切场并调用 A**. Verify the scene and the current mixer. The desk reports the slot used at entry and the start time. Later fader changes can make the live mix differ from that memory.
6. Preload the first scene and repeat with B. Check the resulting file and exported session history. A normal take, including F9 outside review, leaves the mix alone.

## Timing and cancellation

The worker checks the session, exact preload, scene version, standby state, applied mix, memory revision and input locks. Source activation can take time. At the next eligible frame the worker checks the prepared sources and validates the recall against the last completed audio block. Failure keeps the current scene and skips the recall. Check the latest state and preload again if the ticket was consumed.

Master mute and input locks survive the recall. The new sends apply to both sides of a dissolve from its first frame. Optional fader interpolation starts at that same sample and can continue after the transition. The scene event records transition completion after the output variants commit. The mix receipt and the applied mix sample identify the start. Encoders, audio offsets, downstream buffers and platform players can affect perceived timing.

A review belongs to one controller and one preload. The choice is never written into a portable scene or a scheduled playlist. The worker keeps the live memories across controller reattachment. Use a matching worker and desktop. External relays, preview-only sessions and team jobs do not accept linked takes.

## Reproduce

Run `cargo test --locked -p orange-media-worker --bin orange-media-worker -- linked_take`. To check the packaged desktop controls and outputs, set up a disposable profile, matching media worker and FFmpeg as described in [mix memories](mix-memories.md#reproduce). Run the ignored tests serially.

```sh
cargo test --workspace --locked --bin orange-streaming -- --ignored --nocapture --test-threads=1 linked_take_recalls_mix linked_take_in_windows
```

The studio test uses generated colour scenes and a tone at 25 and 30 fps with two loopback RTMP receivers, a recording and a software monitor. The Windows room test checks a 600 ms dissolve, master mute and review invalidation. These tests require no camera, microphone or platform account.
