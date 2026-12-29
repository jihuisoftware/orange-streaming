# Switch scenes when a slideshow finishes

Orange Streaming 0.2.136 lets a finite [slideshow layer](slideshows.md) determine when to take the next scene. Both the independent studio and [Windows rooms](room-switching.md) can use a finite slideshow to trigger a switch or end a playlist. See the [operator steps](../packaging/windows/studio.md#图片播完后切场).

## Prepare an ending

Use **停在末张** to keep the last page visible as the outgoing scene transitions away. Use **播完隐藏** if the layer should disappear after the last page. **循环翻页** has no natural end and cannot drive a take. At least one canvas layout must be enabled with nonzero opacity. Check the actual output canvases, keyframes and any upper layers before going live.

**上场时暂停** holds page one until the operator acts. Leave it off for an unattended presentation. Rehearsal still plays the whole set. Timing follows the programme worker independently of draft playback.

## Take one scene

1. Start a local scene programme in **独立场景制作 → 录制与推流**. Recording alone works for a rehearsal.
2. While the slideshow is live, select the next scene in the draft and choose **预载预览素材**. Wait for the preload to be ready.
3. Under **自动切场**, choose **图片轮播 #… 播完** for the intended layer. Check the page number and the **整组剩** time. This is the time left across all remaining pages, including the rest of the current one.
4. Choose **安排切场…**, check the destination and effect, then **确认自动切场**. The current page keeps its position. If the show is paused, the switch waits for playback to resume.
5. Use **立即切入已安排场景** to take early or **取消自动切场** to disarm. A completed set must be restarted before arming another end condition.

The approval follows the room session, live visit, prepared scene, standby generation, transport revision and duration. Page progress alone leaves a review valid. A manual picture change can invalidate the review.

## Run a playlist

In **场景轮播**, select **图片轮播 #… 播完** on the item containing the pictures. Set a finite round count or continuous repeat for the scene playlist. Each visit uses the saved page order and start mode. The set itself must have a finite end.

- The duration of all pages combined must exceed the incoming transition. Playback starts on the first incoming frame, including the dissolve.
- A delayed [scene card](scene-cards.md) must fit before the planned end when the condition will be used. Allow for the incoming transition as well as the card delay. Skipping pages can leave too little time for an upcoming card. A natural advance waits for narration already in progress.
- The worker waits for the prepared successor. A failed preparation cancels the playlist and leaves the current programme in place.
- Saving or exporting the playlist preserves the end condition and the scene fingerprint. After changing image order or duration, review the affected entry and save again. A reader handling this condition needs 0.2.136 or later.

By default a finite playlist leaves its last scene on air. To stop every destination and finish recording after the last slideshow, choose **本次轮播末项播完后自动下播** during review and **确认轮播并自动下播**. The approval is for that run only. See [final playlist holds](playlist-end.md). The programme can carry out the approved ending in the background.

## Change a linked slideshow

The **播出图片轮播** panel identifies an automatic take, playlist advance or approved shutdown. Check the affected action and select **确认联动操作** or **取消图片操作**. Unlinked controls retain their direct behaviour.

| Operation | Effect on the deadline |
| --- | --- |
| Pause the images | Preserve the exact position. The pending take has no firing time while paused. |
| Continue | Count the remaining portion from the frame that accepts the resume. |
| Jump or step | Start the selected page at its beginning. A paused set remains paused. |
| Restart | Start page one automatically and recalculate the whole duration. |
| Pause the scene playlist | Suspend automatic scene changes. A running set of images still advances. |
| Cancel automatic shutdown | Retain the current programme. During the last hold, release the playlist and remove the link. |
| Enter standby | Cancel the automatic take or playlist. A return to programme does not restore that decision. |

If the set finishes while the scene playlist is paused, resuming the playlist can immediately advance or carry out an approved shutdown. To keep the room live, use **取消自动下播** first. A separate session end timer continues independently.

A linked operation that would miss the next frame's end decision is rejected. A new visit or changed link invalidates an outstanding transport request. History records the page, operation, sample and linkage without image paths or content digests.

## Clock and verification

The clock uses 48,000 audio samples per second and 48 samples per millisecond. With no outstanding pause, the worker selects the first programme frame at or after the last page's end. At 25 fps, a 900 ms remainder spans 22.5 frames and triggers at the next frame boundary, 920 ms after resume. A confirmed final hold closes at that boundary. The preceding frame is the last video frame and pending AAC is drained separately.

Use an isolated test directory with the packaged Windows worker and FFmpeg.

```powershell
cargo test --locked --workspace -- slideshow_end
cargo xtask package-portable
$env:FFMPEG_BIN = (Resolve-Path target/interop/tools/ffmpeg/ffmpeg-9.0.2-essentials_build/bin).Path
$env:ORANGE_TEST_PROGRAM_WORKER = (Resolve-Path target/portable-0.2.181/orange-media-worker.exe).Path
$env:ORANGE_TEST_MEDIA_WORKER = $env:ORANGE_TEST_PROGRAM_WORKER
$env:ORANGE_OUTPUT_TEST_HOME = (New-Item -ItemType Directory -Path (Join-Path $env:TEMP ([guid]::NewGuid()))).FullName
cargo test --locked --workspace --test interop -- slideshow::automation:: --ignored --test-threads=1 --nocapture
cargo test --locked --workspace --bin orange-streaming -- slideshow_end_panel_rechecks_link_and_retains_paused_take --ignored --test-threads=1 --nocapture
```

The [decoder fixture](../apps/media-worker/tests/interop/slide_end.rs) uses generated images, local RTMP receivers, a portrait MP4 and two frame rates. It checks the first automatic cut, a playlist advance with an incoming dissolve, a manually held closing set, the final video packet, the reason for shutdown and cancellation while paused. The [desktop test](../apps/desktop/src/production/tests/slideshow.rs) drives the linked buttons, rejects a draft action and reattaches to the running show. Public accounts, physical devices, sustained runs and native Mac execution still require separate verification.
