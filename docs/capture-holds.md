# Freeze one live capture layer

Use this control to hold a diagram on screen while continuing to speak, or pause a camera picture while another view keeps moving. It works on local scene programmes in the independent studio and classic Windows rooms. It leaves the capture device, microphone, system audio, other layers and the editor preview running.

**A freeze is a presentation tool.** Other layers can still show the same source. A new scene can reveal live input. Use [capture cover](capture-curtain.md) across scene changes to hide a whole group. Use emergency standby to hide and mute the programme.

## During the show

1. Start recording or publishing. Expand **采集画面定格**. Identify the capture by its layer number. Each use of a shared camera, display or window has a separate control.
2. Click **定格 #…**. Wait for the pending notice to clear and inspect the programme monitor. The worker keeps the frame that would have appeared on that programme tick, including any configured capture delay. It applies the same choice to landscape, portrait and any [clean recording](clean-recording.md) that includes the layer. Each layout retains its own crop, masks, position and effects.
3. To return, check the actual source first. Choose **恢复实时 #…** and **确认恢复实时 #…** within ten seconds. Use **取消恢复实时** or Escape to stay frozen. A release starts from the current input. Its delay fills again without replaying what happened during the freeze.
4. A warning above the controls remains visible when the section is closed. The worker owns the hold through controller reattachment. The hold follows the outgoing picture during a transition. A fresh visit starts without it, including a return to the same scene.

If a source is lost, resized, replaced, covered or enters emergency standby, the worker drops the stored frame. **定格帧已清空，保持占位** means the layer stays on a neutral placeholder. Restoring the source, lifting a group cover or leaving standby alone cannot make it live. Resolve the underlying problem, check the source and explicitly resume the layer. Protected-input loss can still trigger full standby.

## Limits and receipts

- The controls apply to available, unlocked visual capture layers. A covered group, transition, stale controller, pending edit or missing input disables changes. A scene can hold up to 64 MiB of RGBA pictures. Each held layer counts its full source size even if another layer shares the same producer. Resume another layer or use a smaller capture when the budget is full.
- The worker verifies the session, scene visit, standby gate, capture revision, source instance, frame dimensions and request age. A queued change is checked again on the programme thread. A new group cover cancels a pending hold or release.
- Applied state is acknowledged only after all outputs accept a programme frame. Session history and diagnostic export include numeric layer IDs, placeholder flags, the revision and the programme position. The held frame and window title stay out of those records. Already published or recorded content cannot be recalled.
- The desktop and worker must both support the feature. Preview-only sessions, upstream packet relays, full-screen presenters and centrally supervised jobs do not offer this control. The saved scene and portable format are unchanged.

## Local verification

Run `cargo test --locked --workspace -- curtain capture_hold` for timing, failure and confirmation checks. For the Windows exercise configure `ORANGE_TEST_PROGRAM_WORKER` and `FFMPEG_BIN` as in the [capture cover guide](capture-curtain.md#reproduce-locally).

```sh
cargo test --locked -p orange-media-worker --test interop -- capture_hold_keeps_one_copy_still --ignored --nocapture --test-threads=1
```

The exercise owns a small non-activating colour window. One copy remains live and the second has a 600 ms delay. The test changes the source during the hold and independently decodes a clean MP4 and two local RTMP receivers at 25 and 30 fps. It checks the release frame, overlay separation, sound, connection continuity and session receipts.
