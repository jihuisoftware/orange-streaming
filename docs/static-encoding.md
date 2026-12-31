# Still pictures and repeating motion on concurrent Mac outputs

When a programme sends two layouts or uses a dedicated clean encoder, each Mac encoder has its own picture history. This helps holding screens, still slides and exact one-second loops such as a small animated badge or a calibration sweep. The worker still renders and checks every picture. Single-encoder sessions, Windows production encoders and external relays keep their existing paths.

## Selecting the encoder

The concurrent worker asks VideoToolbox to [allow hardware acceleration](https://developer.apple.com/documentation/videotoolbox/kvtvideoencoderspecification_enablehardwareacceleratedvideoencoder) and sends an optional [encoding speed preference](https://developer.apple.com/documentation/videotoolbox/kvtcompressionpropertykey_prioritizeencodingspeedoverquality). The speed preference can reduce visual quality on a busy encoder. Review fine text and motion during rehearsal. The configured dimensions, target bitrate, frame rate, H.264 Baseline profile and keyframe requests remain in force.

Each session must open, prepare and return a valid test IDR before its header reaches an output. Failure retries the existing configuration for the same input format, with the packed input fallback still available. The worker queries hardware use after the test frame. A missing answer leaves the selection unknown.

## Reusing a group of pictures

- At a whole programme second the worker can start collecting one group with an actual IDR. It accepts one immediately timestamped AVC access unit per tick with zero composition offset. The remaining packets must contain non-IDR pictures. An extra keyframe or a missing packet disqualifies the group.
- The encoder thread collects all 25 or 30 pictures. It transfers a complete group to the programme thread only with a successful, timely reply. The next second starts at the saved IDR. For each subsequent tick the programme thread reconstructs the expected picture at that point in the cycle. Every RGBA byte must match the new render, including alpha, overlays and credits.
- On a match the lane returns the corresponding compressed packet at the current programme timestamp without dispatching a codec request. Audio, monitoring and the programme clock continue normally. No prediction crosses from a replayed group into newly encoded video.
- A mismatch, new keyframe request or discontinuity retires the group immediately. After reuse, the encoder must produce a fresh IDR for the first live picture, including a mid-cycle emergency cover. A missing IDR triggers [recovery](recording-encoder-recovery.md). Each clean picture has its own independent history.

## Bounding memory and work

The [comparison history](../apps/media-worker/src/native/parallel/still/history.rs) holds one raw image. For a changing picture it stores replacements in 128-byte blocks and remembers each touched block's original contents once for the return to frame zero. A steady slide needs no block payload. The worker abandons collection if more than one fifth of the blocks change in one step, if the combined block payload would exceed a second raw image, or if a changed image has a partial block at the end. A failed comparison cannot recover partway through a group.

At 1080p each full image occupies about 7.9 MiB. The payload bound excludes block indices, vector capacity and bookkeeping. Compressed video is capped separately at one second of the configured bitrate. The history stays in memory per lane. No source image or compressed payload enters session history.

## Check the result

Open **逐帧耗时** in the output controls. **重复画面复用** counts exact local matches. Each contributes one completed picture with zero dispatch time. Its encoding time is the local reconstruction and comparison cost. Compare it with skipped frames, late replies and the dispatch and encode components of the slowest request. The worker still sends at most one frame at a time to each encoder. All outputs share the existing 55 ms deadline.

Run `cargo test --workspace --locked -- static_work` for the state and timing tests. With `FFMPEG_BIN` set to the folder containing FFmpeg, run the decoder check separately.

```sh
cargo test --locked -p orange-media-worker --bin orange-media-worker -- --ignored --test-threads=1 --nocapture native::parallel::still::decode::static_work_decodes_
```

The still check decodes every frame before and after a change during reuse and a forced refresh. The moving check compares the sweep position and white flash on every input phase at both rates. It also checks that a blue cover replaces the loop on its first frame. Each repeated picture must be ready without any codec wait. Windows runs this test with its own codec in the test harness. The Mac workflow uses the actual VideoToolbox configuration. [Playlist receivers](native-playlists.md) independently check output timing and skips. A changing source can require native encoding on every frame. Test motion as well as slides before accepting a machine for live use.
