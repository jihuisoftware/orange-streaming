# Review capture bindings in a room

In the independent studio or a Windows room, use **采集绑定清单…** to find a window, display or camera layer in any scene. This is a local draft operation. It does not change the live scene, control a microphone, schedule a show or start an output.

## Set up a transferred room

1. When previewing a room package, expand **核对待绑定的采集图层**. Check the scene and layer numbers, orientations, delay, masks, [size locks](native-capture.md#lock-the-reviewed-capture-size) and loss protection. A package cannot authorize access to a device.
2. After opening the room, choose **采集绑定清单…** and **定位** on a row. The first number is the scene ID and the second is its layer ID. Locating a layer changes preview selection and can start existing preview subscriptions in that scene. An empty slot stays unbound.
3. [Select a local source](native-capture.md) on the intended layer and inspect the preview. For a window, check that you selected the intended application. A display can include other windows and notifications. Check both layouts, masks and crops.
4. With that layer selected, reopen the list. Check only the compatible layers in other scenes that should use this exact source. All boxes start unchecked. **核对跨场景绑定…** shows the proposed settings. **返回绑定选择** retains the choices. Escape or **关闭绑定清单** discards them.
5. Choose **确认绑定所选图层**. The draft stays on the original preview. Visit each destination and inspect both layouts before any take. Other sources in a destination can still be missing or unavailable.

## What changes

- Only enabled, unlocked, unbound layers of the same input type in other scenes can receive the binding. Windows never substitute for displays. The camera's maximum width and frame rate follow the selected input. Existing placement, crop, orientation, effects, recording exclusion, stretch and per-layer delay stay in place.
- Each selected layer retains its [own masks](source-masks.md) and gains missing exclusions from all active views of the source in the original scene. An operation exceeding eight rectangles on a layer is refused. In the destination, other views of the same source can also gain coverage. Verify important content remains visible.
- Existing loss protection stays enabled. A protected source also enables protection on the selected destinations. A size lock on a source view carries over using the selected preview's delivered dimensions. An incompatible destination size lock blocks selection. A change in the reviewed input, its frame dimensions, producer identity when available or the draft invalidates the review.
- Binding identities exist only in the local editor. A saved draft, scene or room package retains layout and protection settings without device identifiers. Undo reverts the batch. Redo cannot restore a revoked device binding. **解除全部预览绑定** clears all local selections including hidden and locked layers.

## Reproduce locally

Run `cargo test --workspace --locked --bin orange-streaming -- capture_bindings` for the draft and navigation tests. On an interactive Windows test system, add `--ignored --test-threads=1 --nocapture` after the filter for a dedicated colour window. It exercises stale review, two destinations, revocation and a subsequent preview without opening another application or selecting a physical camera.

The [handoff rehearsal](scene-studio.md#Windows-与-Mac-往返复验) also checks that a synthetic camera's size, mask, loss protection and delay survive export and return. The receiving desk must choose its own capture device. A Windows-only rehearsal cannot establish native Mac compatibility.
