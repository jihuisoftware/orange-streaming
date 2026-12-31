# Keep the opening of an external RTMP feed

When a source starts publishing, Orange connects each enabled destination independently. The upstream encoder can deliver its opening keyframe while a destination is still connecting. Missing that picture used to leave the output waiting for the next keyframe. With a three-second upstream interval the first 75 pictures of a 25 fps source could pass before the viewer saw any video.

## During a show

1. Configure the external relay and enable the destinations you intend to publish to. For a private rehearsal leave them disabled and use local recording.
2. Start the upstream encoder. Open the connection details for each destination. **转推开头保留** gives the number of video frames ready at connection acceptance and the age of the first one. This line appears only when a retained opening was available.
3. Check the actual platform player. Connection acceptance, local writes and viewer playback are separate observations. A slow server can still miss the beginning. If the opening is essential, send a holding slide first and wait for the receiving side to confirm video and audio.

## What can be forwarded

- The worker subscribes before accepting a new source for destinations that are already enabled. Enabling another destination or retrying starts a new subscription. Media from a disabled interval, a previous connection attempt or a previous upstream cannot enter the new opening.
- Each connection attempt retains up to 96 compressed media packets and 8 MiB of payload in memory. The oldest retained keyframe must be at most one second old when the connection opens. The limit is measured on the worker clock. The prefix starts at an IDR validated by the ingest parser. A receiver can begin later than the local recording.
- When a limit is reached the worker drops complete prediction chains. A format change, AVC sequence end or reader overrun discards incompatible packets. Without a usable opening, the same connection waits for a fresh upstream keyframe. Existing stale-queue and write limits still apply after acceptance.
- The output sends codec headers before the selected keyframe, rebases timestamps and continues in order with live packets. AVC and AAC payloads stay encoded. A new publisher attempt never reads a recording or replay file. Local scenes and presenters continue requesting fresh keyframes from their own encoders.

## Reproduce with loopback receivers

Set `ORANGE_TEST_PROGRAM_WORKER` to the absolute path of the packaged media worker and `FFMPEG_BIN` to a directory containing FFmpeg with libx264 and AAC plus FFprobe. Run in the repository root.

```sh
cargo test --locked --workspace --bin orange-media-worker -- relay_opening
cargo test --locked -p orange-media-worker --test interop -- --ignored --nocapture --test-threads=1 external_opening_preserves_the_first_idr
```

The [receiver test](../apps/media-worker/tests/interop/opening.rs) sends 110 pictures with a three-second keyframe interval. Two loopback connections wait for different amounts of media before completing their handshakes. The first output must retain all 110 pictures throughout. The second must do the same for a short wait and start at frame 75 after expiry, a disable and re-enable, or a failed attempt. The test decodes both files and compares each video and audio packet with the local recording. Real platform and network conditions require separate checks.
