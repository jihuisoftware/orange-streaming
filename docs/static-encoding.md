# Still pictures and repeating motion on concurrent Mac outputs

When a programme sends two layouts or uses a dedicated clean encoder, each Mac encoder has its own picture history. This helps holding screens, still slides and exact one-second loops such as a small animated badge or a calibration sweep. The worker still renders and checks every picture. Single-encoder sessions, Windows production encoders and external relays keep their existing paths.

## Selecting the encoder

The concurrent worker asks VideoToolbox to [allow hardware acceleration](https://developer.apple.com/documentation/videotoolbox/kvtvideoencoderspecification_enablehardwareacceleratedvideoencoder) and sends an optional [encoding speed preference](https://developer.apple.com/documentation/videotoolbox/kvtcompressionpropertykey_prioritizeencodingspeedoverquality). The speed preference can reduce visual quality on a busy encoder. Review fine text and motion during rehearsal. The configured dimensions, target bitrate, frame rate, H.264 Baseline profile and keyframe requests remain in force.

Each session must open, prepare and return a valid test IDR before its header reaches an output. Failure retries the existing configuration for the same input format, with the packed input fallback still available. The worker queries hardware use after the test frame. A missing answer leaves the selection unknown.

## Preparing an opening before the programme clock starts

On a Mac with concurrent outputs, the worker can prepare the first second of a holding slide or an exact repeating test signal. This gives the encoder time to handle expensive initial frames before the programme starts. One shared 1,500 ms budget covers all the encoders. A slow preparation can add to startup time. It never extends the live 55 ms frame deadline.

- Each encoder considers its own visible layers. A landscape movie can play live while the portrait encoder prepares a static background. Hidden layers, zero-opacity layers and audio-only files do not prevent preparation. A clean recording can omit moving overlays. A visible avatar still needs the live path for its credit. There is no early media seek or capture request.
- Backgrounds, solid layers, static text and still images need one initial composition. Each native encoder still builds the entire sequence of AVC packets. A visible generated sweep needs a new composition on each tick. Motion tracks on that layout, tickers, timers, slideshows, visible movies and live sources use the ordinary live path when they contribute to that output.
- An opening output mask excludes the affected layout from preparation. Team switch configuration and delayed test video skip preparation. Single-encoder output is unchanged.
- Each output prepares its own pictures. The public encoder keeps overlays. The separate clean encoder uses the clean composition. There is no extra codec thread, extra output or separate replay file. The existing two-history limit per lane still applies.
- Only a complete one-second group within the normal payload and history limits can be reused. Every live picture is rendered again, including the first. The exact pixel comparison remains mandatory. A different opening, an emergency cover or any new overlay cannot borrow a mismatched frame. Each transition back to native encoding begins at an IDR.
- If interrupted or incomplete, discard the partial group and require a new keyframe. A late preparation reply is discarded. It cannot appear on the live connection. Cancellation is checked between frames. A pending codec call can still use the rest of the startup budget.
- The prepared pictures never enter a feed during preparation. The mixer and programme clock start afterwards. The native codec reserves one second of internal timestamps. The wrapper checks its packet timestamps and translates them back to programme time, beginning at sample zero. Audio, saved files and receivers see the original programme timeline.

In **逐帧耗时**, **开场预编码已备妥** means a usable group was prepared. **开场预编码未复用** means the preparation did not produce a complete usable group. **开场合成** counts calls to compose that output during preparation. A static layout can report one composition and 25 or 30 prepared frames. The count and elapsed time describe startup work only. Look at **重复画面复用** and the live skip counters to see what happened during playback. A successful preparation cannot guarantee timely encoding of later changes.

## Joining a prepared moving opening

A prepared sweep can provide two independent entry points per second. New subscribers need a picture they can decode without prior frames. Forcing an immediate new keyframe during a repeated sweep can put an idle native encoder back on the live deadline. A slow response can interrupt an existing recording on that canvas.

During opening preparation the worker requests a second IDR at frame 12 of 25 or 15 of 30, counting from zero. This applies only if the first half contains actual pixel changes. Both random access pictures must be verified and the complete group must fit the existing byte and memory budgets. No extra frames are submitted. A fully covered sweep that renders as a still keeps the usual still behaviour.

While that exact cycle repeats, existing outputs keep receiving the current picture. A new receiver waits for the next prepared IDR. A request on an IDR can start immediately. The longest wait from a sampled request is 12 ticks at 25 fps (480 ms) or 14 ticks at 30 fps (about 467 ms). These are programme-clock intervals. Handshake, network and player delays are additional. Each frame is compared in full, including while a new output is waiting. Any changed render leaves that prediction chain immediately. Backup requests, encoder recovery and explicit refreshes still require fresh native encoding.

In **逐帧耗时**, **每秒两个接入点** identifies this opening. **等待下一关键帧** counts coalesced join requests that arrived on a matching delta frame. The counter describes the encoder decision. Check connection history for actual publishing times.

## Reusing a group of pictures

- At a whole programme second the worker can start collecting one group with an actual IDR. It accepts one immediately timestamped AVC access unit per tick with zero composition offset. A regular group must contain only non-IDR pictures after the first picture. An unexpected extra keyframe or a missing packet disqualifies the group. The prepared moving opening above deliberately requests its midpoint IDR.
- The encoder thread collects all 25 or 30 pictures. It transfers a complete group to the programme thread only with a successful, timely reply. The next second starts at the saved IDR. For each subsequent tick the programme thread reconstructs the expected picture at that point in the cycle. Every RGBA byte must match the new render, including alpha, overlays and credits.
- On a match the lane returns the corresponding compressed packet at the current programme timestamp without dispatching a codec request. Audio, monitoring and the programme clock continue normally. No prediction crosses from a replayed group into newly encoded video.
- A mismatch stops the current prediction chain immediately. When returning to native encoding after reuse, the encoder must supply a fresh IDR even on a mid-second emergency cover. A missing IDR triggers [recovery](recording-encoder-recovery.md). A clock gap, explicit refresh, timeout or codec failure clears both saved groups.

## Returning to a scene

A concurrent Mac output can retain the last complete group while it learns or plays another. For instance, switch from a holding slide to a product slide and back. If the holding slide still matches exactly, its original IDR can start a new sequence. Only a full group accepted on this lane can be used. Neither the clean recorder nor another orientation can lend a picture.

- A moving cycle can restart only at a whole programme second. Frame zero restores every changed block before comparison. A mismatch at any subsequent tick returns to a matching IDR or to native encoding.
- A still can also restart between whole seconds. The lane compares every byte, begins at the saved IDR and follows the original packet order through the remaining ticks. The next whole second begins at the IDR again. Even one changed pixel or alpha value prevents a match.
- A new subscriber can use a matching keyframe. Outside the prepared two-entry sequence, the worker asks the native codec for a keyframe if there is no eligible one. Recovery from a missed encoder deadline always requires a fresh picture.
- Each lane permits at most one mid-second restart per programme second. It skips that restart directly after a keyframe and on the last tick of the second. Bytes already delivered in the second plus the proposed prefix must fit the configured one-second video payload budget. This limit controls reuse. Live encoding can still have bitrate peaks.

## One-second slides between clock boundaries

An automated cut can show a still for exactly one second without covering a whole clock-aligned second. For example, at 25 fps a slide that starts five frames into a second has 20 frames before the next boundary and five after it. When returning from local reuse, the encoder can now learn the slide from that single visit. The existing IDR at the cut and the IDR at the next whole second start two independent sequences.

- The worker needs all 25 or 30 timely pictures, exact matches of every RGBA byte, both IDRs at the expected positions and the usual one-second payload budget. Motion, an unexpected keyframe, an explicit refresh or a missing picture invalidates the attempt. Cuts directly after or before a whole second are excluded.
- Only the order of the two complete sequences in memory changes. The live clock, forced keyframes and output timestamps stay unchanged. Re-entry between whole seconds uses a single sequence long enough to reach the next boundary, beginning at its own IDR. If neither sequence fits, the encoder takes the live path.
- The shared 55 ms wait limit, maximum of two histories per lane and one early restart per second still apply. The first visit needs real compression. A slow first submission can still miss its deadline.

## Bounding memory and work

The [comparison history](../apps/media-worker/src/native/parallel/still/history.rs) holds one raw image. For a changing picture it stores replacements in 128-byte blocks and remembers each touched block's original contents once for the return to frame zero. A steady slide needs no block payload. The worker abandons collection if more than one fifth of the blocks change in one step, if the combined block payload would exceed a second raw image, or if a changed image has a partial block at the end. A failed comparison cannot recover partway through a group.

At 1080p each full image occupies about 7.9 MiB. The payload bound excludes block indices, vector capacity and bookkeeping. Each complete group has its own compressed video cap of one second at the configured bitrate. There are at most two histories per lane, including any group under construction. The history stays in memory per lane. No source image or compressed payload enters session history.

## Check the result

Open **逐帧耗时** in the output controls. **重复画面复用** counts exact local matches. Each contributes one completed picture with zero dispatch time. Its encoding time is the local reconstruction and comparison cost. Compare it with skipped frames, late replies and the dispatch and encode components of the slowest request. The worker still sends at most one frame at a time to each encoder. All outputs share the existing 55 ms deadline.

**从已有关键帧恢复** counts starts from a previous group and early keyframes served to subscribers. It excludes continuous repeats on the normal one-second clock. On a native VideoToolbox frame, **像素准备** includes buffer acquisition and conversion, **提交** includes submission and any synchronous callback, and **等待** includes draining the session and waiting for a delayed result. Together these cover part of the encode time. Packet conversion and picture history checks add work outside those intervals. Cached frames have no VideoToolbox breakdown.

Run `cargo test --workspace --locked -- static_work` for the state and timing tests. With `FFMPEG_BIN` set to the folder containing FFmpeg, run the decoder check separately.

```sh
cargo test --locked -p orange-media-worker --bin orange-media-worker -- --ignored --test-threads=1 --nocapture native::parallel::still::decode::
```

The [prepared join test](../apps/media-worker/src/native/parallel/still/decode/joins.rs) decodes two independent subscribers and the full recording with FFmpeg. Each receiver starts with only the AVC configuration and packets from its actual entry point. The test compares every decoded pixel with the matching recording interval and checks the first changed cover. A separate state test requests a join on every phase with no time left to wait for the encoder. The [staged output check](../tools/test-support/staged-output.mjs) matches packet hashes at the observed publisher origin, including when identical intervals appear earlier in the same recording.

The short-visit decoder test alternates two colours for four one-second visits, beginning five frames after a whole second. It decodes every pixel of the scaled pictures and checks each cut, keyframe and timestamp. Only the first second of each colour requires native work. The returning-slide case separately decodes a subscriber joining mid-show.

The [mixed-layout check](../apps/media-worker/src/native/parallel/still/decode/layouts.rs) runs a moving landscape overlay alongside a static portrait and a clean landscape. It compares the live renderer to a fresh one and decodes all three streams. The landscape motion must begin at sample zero. Each static output must need only one opening composition.

The [audio routing check](../apps/media-worker/tests/interop/preflight.rs) plays a clip visible only in the landscape recording. It sends the clip's audio to the portrait receiver and keeps the recording silent. It checks the hidden picture, the changing flash band in the recording and the audio peak on each output. On Mac it also requires the portrait opening to be ready and reused. Native CI includes the failing stage and numeric encoder or decoder observations when available.

The [opening test](../apps/media-worker/src/native/parallel/still/decode/opening.rs) prepares two encoders together and decodes every frame from sample zero. A static red overlay covers a moving sweep on the public canvas, while the clean canvas retains the sweep. Both must change to the same opaque blue cover on the requested frame. Every cache hit must be available with zero wait.

The still check decodes every frame before and after a change during reuse and a forced refresh. The moving check compares the sweep position and white flash on every input phase at both rates. It checks the first blue cover frame, restoration of the loop and a join while the sweep is moving. A third check alternates two slides, decodes from the middle of the show with just the AVC configuration and the new subscriber's packets, then verifies that an explicit refresh returns to the native encoder. Each repeated picture must be ready without any codec wait. Windows runs this test with its own codec in the test harness. The Mac workflow uses the actual VideoToolbox configuration. [Playlist receivers](native-playlists.md) independently check output timing and skips. A changing source can require native encoding on every frame. Test motion as well as slides before accepting a machine for live use.
