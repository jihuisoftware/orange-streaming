# Static video on concurrent Mac outputs

When a programme sends two layouts or uses a dedicated clean encoder, each Mac encoder has its own picture history. This helps holding screens, still slides and pauses. Single-encoder sessions, Windows production encoders and external relays keep their existing paths.

## Selecting the encoder

The concurrent worker asks VideoToolbox to [allow hardware acceleration](https://developer.apple.com/documentation/videotoolbox/kvtvideoencoderspecification_enablehardwareacceleratedvideoencoder) and sends an optional [encoding speed preference](https://developer.apple.com/documentation/videotoolbox/kvtcompressionpropertykey_prioritizeencodingspeedoverquality). The speed preference can reduce visual quality on a busy encoder. Review fine text and motion during rehearsal. The configured dimensions, target bitrate, frame rate, H.264 Baseline profile and keyframe requests remain in force.

Each session must open, prepare and return a valid test IDR before its header reaches an output. Failure retries the existing configuration for the same input format, with the packed input fallback still available. The worker queries hardware use after the test frame. A missing answer leaves the selection unknown.

## Reusing a group of pictures

- At a whole programme second the worker can start collecting one group with an actual IDR. It accepts one immediately timestamped AVC access unit per tick with zero composition offset. The remaining packets must contain non-IDR pictures. An extra keyframe or a missing packet disqualifies the group.
- All 25 or 30 submitted RGBA pictures must match byte for byte. Each later input must still match before any reuse. The next second starts with the saved IDR and follows its dependent packets in order. Every packet carries the current programme timestamp. Audio, monitoring and the programme clock continue normally.
- A pixel change, new keyframe request or discontinuous tick discards the group. The first native picture after reuse must be an IDR, including when an emergency cover replaces the picture. A missing IDR fails the encoder and triggers the existing [recovery path](recording-encoder-recovery.md).
- A lane keeps at most one raw comparison image and one second of compressed picture data within the configured bitrate budget. At 1080p the image occupies about 7.9 MiB. The memory is local to the encoder. No source picture or packet is added to session history.

## Check the result

Open **逐帧耗时** in the output controls. The reuse count covers timely encoder replies only. Compare it with skipped frames, late replies and the dispatch and encode components of the slowest request. The worker still sends at most one frame at a time to each encoder. All outputs share the existing 55 ms deadline.

Run `cargo test --workspace --locked -- static_work` for the state and timing tests. With `FFMPEG_BIN` set to the folder containing FFmpeg, run the decoder check separately.

```sh
cargo test --locked -p orange-media-worker --bin orange-media-worker -- --ignored --exact --nocapture native::parallel::still::decode::static_work_decodes_both_rates_and_a_fresh_cover
```

The decoder checks every frame before and after a change during reuse and a forced refresh. Windows runs this test with its own codec in the test harness. The Mac workflow uses the actual VideoToolbox configuration. [Playlist receivers](native-playlists.md) independently check output timing and skips. A changing source can require native encoding on every frame. Test motion as well as slides before accepting a machine for live use.
