# Audio and video fades on local media

Orange Streaming 0.2.119 adds per-layer fades to MP4, MP3, M4A and WAV files. A presenter can keep speaking while a demonstration fades over the scene, or an audio bed can fade out as the clip ends. No source edits or additional media files are required.

## Prepare a layer

1. Select the local media layer. If only part of the file should play, set its [in and out points](media-trim.md).
2. Expand **素材淡入淡出**. Adjust **声音** to fade the audio. For MP4, adjust **画面** separately to reveal the layers underneath. Enter 0 to disable either edge. The upper limit per edge is 60,000 ms.
3. Use the 500 ms or 1,000 ms shortcuts to set both edges of one row, or copy the settings between rows. The graph shows the effective envelope and current position. If the selection is short, the editor displays the two shortened lengths. Changing the range keeps the requested lengths. Replacing the file clears them.
4. Use [precise preview seeking](media-seek.md) to check the start and end. Listen to the monitor mix before going live. Scene edits take effect on the programme through the ordinary scene take. The live transport displays the requested lengths.
5. For a held final picture, turn off **播完隐藏** and set picture fade-out to zero. With a fade-out, a held picture stays transparent after the clip ends. A repeated clip runs both fades on every pass. Set both edges to zero for seamless playback of a loop already prepared that way.

[Windows instructions](../packaging/windows/studio.md#素材淡入淡出) cover the same controls in the studio and the room editor.

For animated placement and opacity on the scene clock, see [layer motion](layer-motion.md).

## Timing and routing

- The clock starts at the selected in point. Pausing freezes the picture and its opacity. Restart returns to the first sample. Seeking in the draft evaluates the current position directly. A live take that continues an already playing excerpt keeps its current position.
- Linear audio gain is evaluated for each 48 kHz sample before source delay, volume and routing. A block spanning a loop boundary includes the end of one fade and the start of the next. The outgoing and incoming scenes can share decoder progress during a transition while using different fades and volume. Each audio bus continues to deduplicate the same file and range.
- Video opacity is evaluated at each frame's playback position. It multiplies layout opacity and applies to attached subtitles. A layer fading over a background reveals that background. An [ordinary transition](transition-rehearsal.md) still blends the complete scenes. The static transition poster uses the first position, so a fade-in starts transparent.
- When the requested fades overlap, they shrink in proportion to fit the available span between the first and last samples. The envelope reaches full strength at their meeting point. A brief ramp may fit between two video frames. Fades leave the duration, loop boundary, subtitle clock and [playlist end condition](playlist-end.md) unchanged. They do not anticipate an early manual stop or scene cut.

## Portable format

The optional `fades` object belongs to a media clip. This example softly introduces the sound before the picture reaches full opacity.

```json
{
  "fades": {
    "audio": { "in_ms": 400, "out_ms": 700 },
    "video": { "in_ms": 800, "out_ms": 500 }
  }
}
```

Disabled settings are omitted on export. An old scene without fades keeps the same serialized media fields. Use 0.2.119 or later on editors and worker nodes receiving a scene with fades. The reader rejects unknown keys, excessive lengths and nonzero video fades on audio-only formats.

## Reproduce the checks

The default workspace tests exercise the optional format, short ranges, cached frames, subtitles, pause, retained end frames, routing, cross-scene handoff, delayed samples and the editor buttons. On Windows use an isolated test home, the matching portable worker and local FFmpeg tools for native tests.

```powershell
cargo test --locked --workspace
$env:FFMPEG_BIN = (Resolve-Path -LiteralPath target/interop/tools/ffmpeg/ffmpeg-9.0.2-essentials_build/bin).Path
$env:ORANGE_TEST_PROGRAM_WORKER = (Resolve-Path -LiteralPath target/portable-0.2.180/orange-media-worker.exe).Path
$env:ORANGE_TEST_MEDIA_WORKER = $env:ORANGE_TEST_PROGRAM_WORKER
$env:ORANGE_OUTPUT_TEST_HOME = (New-Item -ItemType Directory -Path (Join-Path $env:TEMP ([guid]::NewGuid()))).FullName
cargo test --locked --workspace --test interop -- media::fades:: media::subtitles:: transitions:: --ignored --test-threads=1 --nocapture
cargo test --locked --workspace --bin orange-streaming -- production::tests::seeking:: media_end_honours_both_trim_points_after_pause_and_background_reopen a_verified_local_video_provides_the_first_frame_on_both_canvases --ignored --test-threads=1 --nocapture
```

The [output fixture](../apps/media-worker/tests/interop/fades.rs) transfers a scene, removes the source library and takes the imported copy into a programme with two local receivers and a separate recording. White video and a constant 1 kHz test tone make the two curves measurable. The excerpt runs from 417 to 2,594 ms. Its 2,177 ms period crosses frame boundaries at both 25 and 30 fps. The checker compares decoded brightness with the requested ramp for two loops, using 60% layout opacity in portrait. It measures the 1 kHz component in six 200 ms windows per loop, relative to the full-strength region. The [desktop fixture](../apps/desktop/src/production/tests/seeking.rs) checks six paused positions against the rendered preview. These local checks do not cover physical devices or remote playback.
