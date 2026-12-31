# Cover part of the live programme

Use **节目局部遮挡** in the independent studio or a Windows scene room to cover a fixed area of the programme with an opaque black rectangle. It works even when the area contains several layers, a transition, an information card or captions. The setting belongs to the running session. It also covers the matching [clean recording](clean-recording.md).

Use [opening masks](opening-masks.md) to protect the first frame. During the show choose **另存当前遮挡方案…** to save the current layout for a later session.

**Keep sensitive material off the programme until you have checked the applied masks on every relevant output.** A draft rectangle does nothing to a stream. Previously delivered frames and recorded files cannot be changed. If the material is already visible, use emergency standby first.

## Select an area

1. Start a local scene recording to rehearse. Open **节目局部遮挡** under the live controls. Choose **横屏遮挡** or **竖屏遮挡**. The worker lists only canvases configured for this session.
2. Select the corresponding canvas in **节目监看** and turn off synchronized listening for a live guide. If that picture is unavailable, the tool shows a grey position diagram. Drag to draw a rectangle or use **上沿**, **下沿**, **左侧**, **右侧** or **整幅**. Adjust the width, height, left and top fields in thousandths of the canvas. Allow a margin for movement.
3. Click **添加节目遮挡**. For a matching area on both layouts, select **同时遮挡另一画幅相同比例区域** and **两幅同时添加遮挡**. The worker checks both canvases before applying either change. Use separate rectangles if the private area is in different places.
4. Wait for the pending message to clear. Check the [programme and clean views](output-monitoring.md) separately. The editor shows an orange draft and numbered masks. Verify the actual output without those guides. The count remains visible when the controls are collapsed.
5. Before revealing content, remove sensitive material from the underlying sources. Select the canvas and click **解除第 1 处…** for the corresponding number. Check the highlighted area and choose **确认解除这一处** within ten seconds. **取消解除**, Escape, closing the controls or changing canvases discards the confirmation. Removing a rectangle affects only the selected canvas.

## Scope and limits

- Masks stay in the same programme coordinates through cuts, dissolves, changes to live layers, recording splits and background handoff. They cannot follow a moving window. Use [source masks](source-masks.md) to follow a layer or [capture cover](capture-curtain.md) to hide every window and display or all cameras.
- The worker applies the mask after programme composition and before required model attribution. The emergency slate and standby material remain visible in full. Check your backup material separately. You can add protection for the underlying programme during standby. Removing it requires a live programme and fresh confirmation.
- Use up to eight rectangles on each canvas. Width and height must be at least one percent. The renderer rounds outwards to even pixel boundaries. Overlapping rectangles remain independent. The original layer, source files, editor preview and scene exports are unchanged. Audio continues.
- The worker checks the session, scene visit, standby state, cover revision and age before applying a command. A pending take, unsupported canvas, invalid bounds, repeated rectangle or stale removal is refused. The monitor uses the existing cover frame fence. History and diagnostic exports record only the counts, revision and programme sample for each applied change.
- A new session uses the opening selection. Live edits stay in the running session. Opening input protection is available [before the first frame](opening-inputs.md). External packet relays, supervised jobs and full-screen presenter programmes do not offer this scene control.

## Regression checks

Run `cargo test --locked --workspace -- output_mask` for pixel bounds, control freshness, standby and two-canvas atomicity. Use the isolated profile, matching worker and FFmpeg setup in [output monitoring](output-monitoring.md) for the packaged check.

```sh
cargo test --locked --workspace --bin orange-streaming -- output_masks_survive_reattachment --ignored --nocapture --test-threads=1
```

The exercise decodes the landscape and portrait RTMP receivers and an independently rendered clean MP4. It checks the first and last covered frame at both rates, a live graphic, a dissolve, independent release, sound, stale requests and redacted receipts.
