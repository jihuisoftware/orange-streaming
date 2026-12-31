# Save a replay that includes what happens next

When a presenter starts answering a question or a product demonstration is underway, capture the lead-in and the next few seconds together. This is available during local recording in the independent studio and Windows rooms, including recorded external RTMP feeds.

## Choose a time window

1. In the recording controls choose 10, 15, 30 or 60 seconds under **即时回放** and select **开启缓存**. Wait for a keyframe, enough pictures and audio. The worker must support delayed saves.
2. When the moment begins, choose a button under **含后续画面**. For example, **再录 5 秒** with a 30-second buffer keeps up to 25 seconds before the request and another five seconds of incoming video. Shorter buttons leave more room for the lead-in.
3. Check the retained lead-in and remaining time in the recording controls. Progress follows the worker's video timestamps. An external source may need additional time for audio to arrive. **取消延后保存** cancels only the pending capture and keeps the rolling buffer available.
4. Once the media reaches the end of the window, the worker starts the MP4 write automatically. The cancellation button disappears. Check the saved number, duration and registration status. **静音查看回放** opens a local review. A saved clip is separate from the original recording and survives rolling deletion.

**保存回放** and **F4** still take an immediate snapshot. Only one request can collect or write at a time. No request can be queued behind another.

| Buffer | Choices for subsequent video |
| --- | --- |
| 10 seconds | 2 or 5 seconds |
| 15 seconds | 2, 5 or 10 seconds |
| 30 seconds | 2, 5, 10 or 15 seconds |
| 60 seconds | 2, 5, 10, 15 or 30 seconds |

## What the file contains

The total window is a limit. The worker starts at the earliest available keyframe inside the remaining lead-in. A partly filled buffer or infrequent keyframes can shorten the clip. At least half a second of eligible video and nearby audio must remain at the trigger. The file ends at a packet boundary. With reordered external video, the existing remuxer can shorten the tail to the last contiguous video sequence covered by received audio.

The file uses the recording picture and recording mix, including any [clean recording](clean-recording.md) selection. A microphone or media track excluded from the stream may still be audible in the replay. Check the saved file before sharing.

Ordinary file splits do not reset a pending capture. A [directory change](recording-relocation.md) after the request leaves its target folder unchanged. Keep that folder available and leave room for the additional MP4. A successful background handoff leaves the worker in charge of the request.

## Interruptions and limits

- Before the cut is ready, pausing or stopping the recording, closing the buffer, losing the source, a codec change or an encoder gap cancels the unfinished capture. A restarted recording begins with caching off. No partial replay is published and a cancelled capture does not consume a clip number.
- After the worker passes a complete cut to the writer, closing the buffer does not cancel the write. The existing disk reserve, temporary file, duration, index and audio checks still apply. A failed replay export leaves the main recording running.
- The [worker](../apps/media-worker/src/recording/replay/postroll.rs) shares references to compressed packets. The rolling buffer and pending cut each have a 64 MiB payload limit and an 8,192-packet limit. The worker abandons a future cut that would exceed its budget. It never evicts the selected moment to make room for later packets.
- New commands use the existing authenticated session, recording run, buffer revision and three-second freshness checks. Reaching the end or cancelling advances the revision. A late cancellation cannot affect another clip.

## Verify locally

Use a disposable profile, matching worker and FFmpeg as in [instant replay](instant-replay.md#test-live-review). The room check requires Windows. The external test reads the worker from `ORANGE_TEST_PROGRAM_WORKER`.

```sh
cargo test --workspace --locked -- postroll_
cargo test --workspace --locked --bin orange-streaming -- postroll_save_spans windows_room_reviews_a_saved_clip --ignored --nocapture --test-threads=1
cargo test --workspace --locked --test interop -- postroll_external_keeps --ignored --nocapture --test-threads=1
```
