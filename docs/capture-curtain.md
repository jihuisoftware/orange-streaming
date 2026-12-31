# Cover live captures without muting the show

In a local scene show, cover all windows and displays while you switch documents, or cover all camera layers during a break. The two switches are independent. A screen cover leaves cameras available. Both can be on together.

For a still image on only one layer, use [capture freeze](capture-holds.md). Applying a group cover clears any frozen images in that group. After lifting the cover, resume those individual layers separately.

To hide a fixed part of the final picture, use [programme masks](output-masks.md). They apply to both the programme and the corresponding clean recording.

**This is a programme picture control.** The devices keep running. Your draft preview, microphone, system audio, local media, other graphics and presenter continue. Other layers may also contain private information. For a silent full-screen fallback, use [emergency standby](../packaging/windows/studio.md#紧急切换与结束本场). Neither action can retract media already encoded, transmitted or recorded.

## During a show

1. Start a scene programme in the independent studio or a local Windows room. Open **采集画面遮挡** in the live desk. Check the number of layers for each group. During a transition both scenes can contribute.
2. Choose **遮挡窗口和显示器** or **遮挡摄像头**. You can also arm a group with no current layers. The setting covers that group in later takes, including automated scene changes.
3. **Wait for the applied status and inspect the programme monitor before exposing sensitive material.** While the switch is pending, delivery is unconfirmed. Each affected capture uses its neutral unavailable-source placeholder, with the existing layer placement and opacity. Other layers remain in their original order. Both canvases and clean recordings use the same decision. Verify the platform player separately.
4. To return, first bring the intended picture back on the local device and review the source, crop and masks. Choose **恢复窗口和显示器…** or **恢复摄像头…**. Confirm the corresponding group within ten seconds. **保持遮挡** or Escape cancels the review. The release also allows future scenes in the session to use those inputs.
5. A warning stays visible when the section is collapsed. The media worker retains the setting through background operation and controller reattachment. Ending the session clears it. A new broadcast uses the current [opening input settings](opening-inputs.md). Both groups are open by default.

If a device is unavailable, restore it or take a healthy scene before releasing. Existing source-loss protection still monitors the underlying capture during a cover. A protected input can trigger full standby. Resolve that fault and exit standby separately. Leaving standby never releases an existing capture cover.

## Timing and scope

The worker samples raw health first. Before applying video delay it removes covered capture frames from both sides of a transition. This drops their individual delay histories. On release the delay starts again from the current available input. An unrelated capture group keeps its delay. A release is refused if its session, scene visit, standby revision, capture producer, dimensions or availability changed during review. A new block cancels a queued release.

After all output variants accept a frame, the session history and redacted diagnostic export record the changed group flags, revision and programme sample. They contain no window title or device identifier. A client without matching worker support offers no controls. External packet relays, supervised jobs, preview-only workers and full-screen presenter programmes are outside this control's scope.

## Reproduce locally

Run `cargo test --workspace --locked -- curtain` for the frame and control checks. For the ignored studio exercise, set a fresh `ORANGE_OUTPUT_TEST_HOME`, isolate the application profile and set `ORANGE_TEST_MEDIA_WORKER` to the matching packaged worker. Run `cargo test --workspace --locked --bin orange-streaming -- capture_curtain_prearms --ignored --nocapture --test-threads=1`.

For the Windows test set `ORANGE_TEST_PROGRAM_WORKER` to the same worker and `FFMPEG_BIN` to a directory containing FFmpeg and FFprobe. Run `cargo test --locked -p orange-media-worker --test interop -- capture_curtain_survives --ignored --nocapture --test-threads=1`. This opens a dedicated test window and loopback receivers. It checks direct and delayed copies during a dissolve at 25 and 30 fps, compares every decoded frame in both orientations and a clean recording, and measures audio during the covered interval.
