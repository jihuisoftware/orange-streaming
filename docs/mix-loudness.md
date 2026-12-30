# Compare three mix loudness readings

Use the peak meter to avoid clipping. Use the loudness table to compare the perceived level of a demonstration, a presenter and a music bed. A quieter number is more negative. For example, a change from −22 to −19 LUFS is an increase of 3 LU. The meter never changes the gain.

## Rehearse without devices

1. In the [independent mixer](sound-desk.md) enable both test tones. Disable the system send for recording and leave both monitor sends off.
2. Expand **预演响度 · LUFS**. After three seconds compare the streaming and recording columns. The recording has one tone, the stream has two and the monitor stays silent.
3. Change a send or fader. Select **重新测量预演** for a fresh comparison. This resets the three loudness histories together. Pending delays, compression, routing and a running WAV trial continue. Disconnecting or flushing the rehearsal mixer also clears the measurement.

## During a show

Expand **节目混音响度 · LUFS** beside the output peak meters in the independent studio or the local Windows room mixer. The media worker measures the actual mixed mono samples after gain, ducking, limiting and clipping, before AAC encoding and headphone volume. A stream, a recording and local monitoring each have their own measurement. Landscape and portrait destinations share the same public sound.

| Reading | How to use it |
| --- | --- |
| 瞬时 | The latest 400 ms. Check a sudden level change. |
| 短时 | The latest 3 seconds. Compare a speaking voice with a clip. |
| 累计 | Estimated gated loudness of the mix since measurement started. Sustained silence has little influence. |
| 最高短时 | The highest complete 3-second reading. Use this alongside the sample peak to identify loud passages. |

**测量中** means the window is incomplete. **—** means the level is extremely low or no block has passed the gate. A previous cumulative value can remain visible after mute. For sustained silence on an active output, use [silence warnings](silence-watch.md).

Mixing continues across cuts, recording pauses, file splits, device changes and desk handoffs. A disconnected destination, a paused recorder or an unopened listening device can still have a non-silent mix. Check actual recordings and platform playback separately. External compressed relay does not pass through these mixers.

## Review and export

Under **场次记录** or **场次与录像**, look for **混音响度**. A worker with local history reports at each completed minute of mixed audio and when the mixer closes after at least 400 ms. A forced exit or a dropped history observation can leave a partial record. Each row covers the full measurement so far. Use the latest row for the session.

Diagnostic JSONL events use `kind=mix_loudness`. Each `stream`, `recording` and `monitor` reading stores elapsed 100 ms steps in `tenths` and levels in tenths of a LUFS. A missing measurement is null. The records contain no samples or endpoint identifiers. Older workers that omit the readings still display their existing peak meters.

## Measurement method

The implementation uses the [ITU-R BS.1770-5 Annex 1](https://www.itu.int/dms_pubrec/itu-r/rec/bs/R-REC-BS.1770-5-202311-I%21%21PDF-E.pdf) K-weighting coefficients for 48 kHz mono and the [EBU Tech 3341](https://tech.ebu.ch/docs/tech/tech3341.pdf) momentary and short-term windows. It advances every 4,800 samples at either video rate. The cumulative estimate uses overlapping 400 ms blocks, an absolute gate of −70 LUFS and a relative gate 10 LU below the absolute-gated mean. Partial blocks are omitted.

To bound memory in long shows, each bus stores 30 recent energy values and 8,001 histogram bins with an exact block count and accumulated linear power. Bins are spaced by 0.01 LU. When the relative threshold falls within a bin, the bin mean decides inclusion. Values near that threshold can differ from a meter retaining every block. This is an operating aid. It does not measure true peak, loudness range or playback at the receiver.

## Reproduce

Set `FFMPEG_BIN` to a directory containing FFmpeg with the ebur128 and ametadata filters. The second command checks generated mono PCM against FFmpeg at 100 ms intervals. For the last command, use the isolated profile and packaged worker setup in [silence warnings](silence-watch.md).

```powershell
cargo test --locked --workspace -- loudness
cargo test --locked -p orange-program -- mono_loudness_matches_independent_ffmpeg_windows --ignored --nocapture
cargo test --locked --bin orange-streaming -- sustained_silence_is_scoped_to_each_bus_and_logged_without_a_desk room_silence_watch_ignores_a_paused_recorder_and_suspends_during_cover --ignored --nocapture --test-threads=1
```
