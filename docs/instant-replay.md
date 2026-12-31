# Instant replay during recording

Orange Streaming 0.2.129 can save a recent passage of the recording as a separate local MP4 while the show continues. The independent studio and Windows room controls share the same feature. It works with recorded scene programmes and recorded external RTMP feeds. A stream without a local recording has no replay buffer.

For a moment that is still unfolding, [include subsequent video](replay-postroll.md). The extra seconds count toward the selected window. The immediate F4 shortcut stays available when no save is pending.

## Use the buffer

1. Start recording. In the recording controls, choose **即时回放** and select 10, 15, 30 or 60 seconds. The selector starts at 30 seconds. Click **开启缓存**. Every new recording run starts with caching off.
2. Wait for a new keyframe and enough audio and video. The display shows the currently buffered video span and the encoded payload size. The time can be shorter than the selection while the buffer fills, after a reset or when older pictures have to be dropped together.
3. When something worth keeping happens, click **保存回放** or press **F4** with the controls open and the app focused. Use the button while typing. The shortcut ignores modifiers and key repeats. Only one replay can be written at a time. The live buffer continues to receive new packets during the save.
4. Wait for the saved number and duration. **复制回放路径** copies the file location. Each save creates an independent `Orange-Replay-*.mp4` in the recording directory, including when the original recording is FLV. A session may accept up to 4096 saves. If the local history update cannot be confirmed, keep the displayed path.
5. **关闭并清空** releases the live buffer. An MP4 already being written finishes separately. A pending request still collecting future packets is cancelled. Pausing, a source disconnect, an encoder gap or a codec change clears the buffered interval. If caching remains enabled, it starts filling again from a fresh keyframe. Stopping the recording switches caching off.

A normal file split with unchanged media configuration keeps the buffer intact. A saved replay can span several original files and survives rolling deletion. Replays use additional disk space and require separate cleanup. **The replay contains the recording mix.** It can include sounds omitted from a public stream. Check the file before sharing.

After the show, refresh the session archive, expand **即时回放** and choose **回放录像**. Playback opens muted. You can [trim the saved MP4](recording-highlights.md) further. **F5** continues to create a [bookmark](recording-bookmarks.md) without creating a media file. See the [Windows instructions](../packaging/windows/studio.md#保存即时回放).

With [clean recording](clean-recording.md) enabled, replays use the clean picture. Check the content exposed beneath omitted overlays as well as the recording mix before sharing.

## Review a saved replay during the show

In the independent studio or a Windows room, save a replay and wait for its number. Select **静音查看回放**. A separate window plays the completed MP4 on this computer. The recording and replay buffer keep running. It is also possible to check the last saved file while recording is paused or after **关闭并清空** has released the buffer.

**Check screen sharing before opening the window.** This preview can show the clean recording without public overlays. The original sound level and waveform can reveal activity on recording-only channels. The player never opens a speaker or sends media to the programme. A display capture of the desktop can still include the window.

- Pause, drag the timeline or jump five seconds. **逐帧对齐音画** opens nearby frames and the recorded waveform. **返回静音回放** returns to a paused picture.
- Save again with F4 while the preview is open. The earlier clip stays selected. **查看最新回放** switches to the new file. Close with **关闭回放预览** or the window close button. Neither action deletes a file.
- To keep a shorter, silent copy, choose **截取静音高光…**. The full saved replay starts selected. Set the in and out points, then choose **检查可导出范围**. Review the keyframe alignment, preview the cut and choose **确认保存静音高光**. Check the actual start if your selection begins between keyframes.
- Wait for **复制片段路径** before switching clips or closing the preview. A new `Orange-silent-highlight-*.mp4` appears next to the selected replay. The original keeps its recording mix. The new file has silent AAC audio. **All retained pictures still show the recording view.** Review any sensitive details before sharing. No automatic upload or scene change occurs.
- A different session or recording run clears the preview. Use the session archive for earlier clips or [exports with the original sound](recording-highlights.md). Closing or replacing a preview requests cancellation of pending work. A completed highlight remains on disk outside rolling retention.
- The [live controls](../apps/desktop/src/history/instant.rs) only offer the completed replay reported by the current run. The [reader](../apps/desktop/src/history/review/live.rs) checks the byte count and file metadata on its own thread. It rejects a missing file, a symbolic link or a revision change on a later seek. The metadata checks do not verify file contents. An unreadable replay leaves recording controls available.

The [live highlight writer](../apps/desktop/src/history/review/highlight/live.rs) checks available space in the replay directory before copying and at intervals of about 4 MiB. It allows for the recording reserve, remaining source payload and 4 MiB for overhead. This check cannot guarantee space against concurrent writes. If storage or the configured reserve cannot be checked, use the archive after recording. The writer uses a temporary file, checks the result and publishes without overwriting. It has no speaker, publishing connection or file picker.

## Recording behavior

- The [buffer](../apps/media-worker/src/recording/replay.rs) receives only packets admitted to the selected recording canvas. It stores at most 64 MiB of encoded payload and 8192 packets. It evicts dependent video until a complete keyframe start remains and discards corresponding earlier audio. The limits exclude codec headers, queue bookkeeping and a snapshot undergoing export. A pending snapshot can hold another full window as the active buffer advances.
- The controller checks the authenticated session, recording run, buffer revision and worker time. A command over three seconds old or from a future observation is rejected. The buffer requires at least half a second of video and nearby audio. A source stall, backward clock or a large timestamp jump invalidates the old interval. Normal 32-bit timestamp rollover is supported.
- The [replay writer](../apps/media-worker/src/recording/replay/writer.rs) uses frozen packet references and a private copy of the recording audio tail. File and codec operations run off the programme thread. Video is remuxed without re-encoding. Native programmes can flush a short final AAC tail from the accepted PCM. For an external feed, the writer uses only received packets, stops before a video reference would exceed available audio coverage and trims audio to the retained presentation interval. With reordered pictures this can shorten the end.
- The writer checks available space against the recording reserve, the live writer's queue budget and extra space for fragments and indexes. It writes a temporary file, patches the duration, syncs and checks the completed MP4, then publishes under an unused name. Checks include packet counts, seek index and audio coverage. A failed save does not stop the ongoing recording or stream. Actual storage faults can still affect both writers.
- [Session history](../crates/sessions/src/clips.rs) stores replay entries separately from rolling segments and recovery copies. Local paths are omitted from diagnostic exports. The history database contains references to the saved files. A database backup alone cannot recreate a video.

## Test live review

Use a dedicated PowerShell session, a matching portable build and FFmpeg. The [studio test](../apps/desktop/src/production/tests/clean/replay.rs) runs at 25 and 30 fps. It saves two private replays, pauses and opens the waveform while streaming to two local receivers. Independent decoding checks every sampled picture and the audio peak of each output, recording and replay. The private material is green with a tone. Both public layouts are red and silent. The test also saves a silent cut of the first replay after the second arrives, then checks that the cut is green, has zero audio peak and leaves the live connections intact.

```powershell
cargo test --locked -p orange-streaming --bin orange-streaming -- history::instant:: history::review::live::
$env:FFMPEG_BIN = (Resolve-Path target/interop/tools/ffmpeg/ffmpeg-9.0.2-essentials_build/bin).Path
$env:ORANGE_TEST_MEDIA_WORKER = (Resolve-Path target/portable-0.2.182/orange-media-worker.exe).Path
$env:ORANGE_OUTPUT_TEST_HOME = (New-Item -ItemType Directory -Path (Join-Path $env:TEMP ([guid]::NewGuid().ToString()))).FullName
$env:LOCALAPPDATA = $env:ORANGE_OUTPUT_TEST_HOME
cargo test --locked -p orange-streaming --bin orange-streaming -- saved_replay_stays_private_while_both_outputs_and_recording_continue windows_room_reviews_a_saved_clip_while_recording_is_paused --ignored --test-threads=1 --nocapture
```

The [Windows room test](../apps/desktop/src/relay/recording.rs) saves a clip, pauses recording and checks that the buffer is empty. It uses the room controls to view the saved file without restarting the recording clock. It then resumes and checks both connections and the completed parts.

## Local regression

Use a dedicated PowerShell session at the workspace root on Windows with FFmpeg and FFprobe on the path. The desktop test reads the first worker test’s two output folders. The directory-change test creates its own temporary copy of the same folder structure.

```powershell
cargo test --workspace --locked --bin orange-media-worker -- recording::replay::
cargo test --workspace --locked --bin orange-streaming -- history::instant::
cargo xtask package-portable
$env:ORANGE_TEST_PROGRAM_WORKER = (Resolve-Path target/portable-0.2.182/orange-media-worker.exe).Path
$env:ORANGE_TEST_REPLAY_DIR = (New-Item -ItemType Directory -Path "target/replays-$([guid]::NewGuid())").FullName
cargo test --workspace --locked --test interop -- routing::instant::instant_replays_span_recording_splits_and_keep_recording_audio_private --ignored --test-threads=1 --nocapture
cargo test --workspace --locked --bin orange-streaming -- history::review::tests::reopen_saved_replay_from_archive_and_seek_past_the_first_split --ignored --exact --nocapture
$env:ORANGE_TEST_REPLAY_DIR = $null
cargo test --workspace --locked --test interop -- routing::instant::instant_replay_tracks_a_directory_change_without_resetting_the_buffer recording::mp4::external_avc_muxes_stereo_44100_and_preserves_composition_offsets --ignored --test-threads=1 --nocapture
```

The [local receiver test](../apps/media-worker/tests/interop/instant.rs) uses 500 Hz for the stream, 1000 Hz for the recording and 1500 Hz for the monitor. It checks audio isolation in decoded files, video packet hashes, stream continuity, rolling expiry, pause and restart. The external fixture uses two local RTMP connections with reordered H.264 pictures and 44.1 kHz stereo. The desktop test opens the saved clips through the archive, seeks past an original split and checks highlight selection. These are local tests. Physical storage and devices, real platforms, sustained sessions and native Mac operation still need separate verification.
