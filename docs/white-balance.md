# Match a layer's white balance and midtones

Use the same controls in the independent studio and Windows room editor. Each layer has separate landscape and portrait settings. For example, a camera can look too blue beside a product image. Put a neutral gray card in the shot, correct the camera in the draft, then compare both views before sending the scene live.

## Try the practice scene

Import [GrayCard.orange-scene](../assets/templates/GrayCard.orange-scene) using **导入场景包**. It contains editable shapes and labels and requires no device. Select **色块 #12**. Pick the middle of patch A in the programme draft using the steps below. Its blue cast should disappear and it should match patch B. The resulting settings are warmth 68, tint 24 and midtones 100%. Undo to compare, then try the other orientation.

![Landscape preview with the blue-gray original and corrected gray card](evidence/gray-card-landscape.png)

[Portrait preview](evidence/gray-card-portrait.png) · Both examples show the practice scene before you adjust patch A.

## Pick a reference

1. Select the layer and the canvas. Unlock the layer, make it visible and set its opacity to 100%. For a moving layer, choose a moment when it is fully visible.
2. Open **图层效果 → 白平衡与中间调** and choose **点选灰白参考…**. The editor suspends ordinary canvas dragging and taking this draft while waiting for a reference.
3. In the programme draft, click a matte gray area that should appear neutral. If comparing with a clean file, use the left image. The picker checks a 5 × 5 patch in preview pixels. Dark shadows, clipped whites, strong casts, edges and high variation can make the estimate unreliable. Use another patch if the editor declines it.
4. Inspect the correction. A successful selection creates one undoable edit when the values change. Picking again replaces the estimate and preserves the midtone setting. Use **取消取样** or Escape to leave without changing the layer.

A selection requires an available, opaque source. Keep the patch clear of source masks, keying, rounded corners, borders, credits and other layers. A higher layer's rectangle can block selection even if it contains transparent pixels. The picker uses the existing preview and never opens a second camera or uploads a separate unmasked texture.

## Adjust by eye

| Control | Range | Effect |
| --- | --- | --- |
| 色温 | −100 to 100 | Negative values cool the image. Positive values warm it. |
| 色调 | −100 to 100 | Negative values move toward green. Positive values move toward magenta. |
| 中间调 | 50% to 200% | 100% is neutral. Higher values lift the middle of the tone curve. |

**还原白平衡** clears warmth and tint. **还原色彩** also restores gamma, brightness, contrast and saturation. **复制效果到竖屏** or **复制效果到横屏** copies all layer effects, including keys, borders and shadows. Layer position, crop and opacity remain separate. These are draft edits. Review the [clean recording](clean-recording.md) and take the saved scene when ready.

## Rendering and transfer

Source exclusions run before sampling colors. The chroma matte and spill reduction use the original input. Channel curves then correct the color cast while keeping black and white fixed. Saturation, contrast and brightness follow. Gamma is applied last, before framing and blending. Lookup tables are built when preparing the layer. The shared source pixels and alpha remain unchanged. The controls use relative RGB adjustments and do not measure color temperature in kelvin.

The scene and asset-free layout retain only the numeric settings. A default balance omits the optional `effects.balance` field, so unedited scenes keep their existing representation. Use compatible readers for corrected scenes. Original media can still travel with a scene package. [Source masks](source-masks.md) affect the rendered output only.

## Verification

Run `cargo test --locked --workspace -- white_balance` for core and editor checks. For the encoded test set up the matching packaged worker, isolated profile, FFmpeg and FFprobe as described in [the output guide](studio-output.md). Run the following command.

```sh
cargo test --locked --workspace --bin orange-streaming -- --ignored --nocapture --test-threads=1 white_balance_survives_scene_transfer_and_clean_output
```

The test generates a calibration image, exports and imports the scene, then checks every decoded frame of the landscape and portrait streams and a clean MP4 at 25 and 30 fps. It compares a corrected patch, a manually cooled patch, a chroma key, an opaque source mask, a transparent band and an overlay.
