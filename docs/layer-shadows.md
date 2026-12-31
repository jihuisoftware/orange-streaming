# Layer shadows and glows

Use a shadow to separate a presenter, product or screen inset from the background. A glow uses a bright shadow color with little or no offset. The effect belongs to one layout of one layer. It follows the visible shape of the layer, including transparent images and the keyed edges of a camera or video.

## Open the Moonlight waiting scene

Select **添加光影暖场** in the scene editor to append **月光电台 · 暖场**. The [standalone scene](../assets/templates/Moonlight.orange-scene) opens through **导入场景包** as well. Choose one method to avoid adding it twice.

The moon, stars, clouds, station name and opening message are editable layers. Select the first layer to adjust the amber glow. Try hiding the cloud layers and replaying the motion. The portrait version stacks the illustration above the title. The template contains no camera, microphone, external file or programme timer. Review the text and take it to air manually.

![Landscape Moonlight title with glowing moon and animated clouds](evidence/moonlight-landscape.png)

[Portrait layout](evidence/moonlight-portrait.png) · Both frames were rendered from the same scene at 2.8 seconds.

Use [white balance and midtones](white-balance.md) to match a foreground with the background lighting. The shadow keeps its own color and opacity.

## Prepare a shot

1. In the independent studio or a local Windows scene room, select a visual layer and one orientation. Leave some space between the layer and the canvas edges. A picture filling the whole canvas can hide its own shadow.
2. Open **图层效果**. Choose **柔和阴影** for a dark offset shadow, **暖色光晕** for a centered amber glow or **图层投影** for the default settings.
3. Set the color and **投影浓度**. **柔化范围** controls the spread. Zero gives a sharp silhouette. Positive **水平偏移** moves right and positive **垂直偏移** moves down. Negative values reverse those directions.
4. Inspect both orientations. **复制效果到竖屏** or **复制效果到横屏** copies all effects, including keying and color correction. Bounds, crop and layout opacity remain independent. Uncheck **图层投影** to remove only the shadow. Use undo to recover the previous settings.
5. Review the [clean recording](clean-recording.md) when excluding a layer. Take the draft only after checking the actual previews. The effect also works in a local recording without a model, platform account or external encoder.

Offsets range from −250 to 250 thousandths of the shorter displayed edge. Softness ranges from 0 to 150 thousandths. For a fitted 640 × 360 picture an offset of 50 moves the shadow 18 pixels. The controls scale with the picture size. The canvas clips any overflow.

## What reaches the outputs

- The compositor uses the source crop and orientation, [exclusion masks](source-masks.md), keying, rounded corners and border to determine coverage. A masked area casts the shape of its opaque cover. Neither the hidden color nor the hidden transparency is used. An unavailable source casts no shadow. Video subtitle overlays are drawn separately.
- The effect is placed immediately behind its owner. Higher layers can cover it. Live fades, authored motion and media opacity affect the foreground and shadow together. A clean recording omits both for an excluded overlay. Shadows never modify the shared source or an audio mix.
- The mask is computed at the canvas resolution. Static masks can be reused during fades and translations. A changed live image requires another pass. Check frame timing with the intended layers and both outputs before a show.
- The optional `effects.shadow` field is omitted when disabled. Original layouts and scene fingerprints are preserved when no shadow is present. Use a matching development build or later compatible reader on every desk and node before moving a shadowed scene. The original 0.2.188 installer predates this field.

## Local verification

Run `cargo test --locked -p orange-program --lib -- scene::render::shadow scene::render::clean_tests` for alpha, keyed masks, clipping, corner coverage, clean recording and cache invalidation. Use `cargo test --locked -p orange-program --lib -- changing_presenter_shadow_cost --ignored --nocapture --test-threads=1` to time two 720p compositions with an animated input. This measures compositing alone.

For a recording and two local RTMP receivers, use the matching packaged media worker, an isolated profile, FFmpeg and FFprobe as in the [studio output checks](studio-output.md). Run `cargo test --workspace --locked --bin orange-streaming -- keyed_shadow_follows_layer_fade --ignored --test-threads=1 --nocapture`. The fixture uses a green field, a transparent gap and an opaque foreground. It compares every decoded frame at 25 and 30 fps with the intended fade and checks that all clean recording pixels stay near the solid background.
