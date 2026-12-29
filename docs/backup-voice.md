# One-shot backup voice

A local presenter can keep one approved response in memory for the current show. A short “Please give me a moment” works for a missing voice or a failed announcement. Choose a line that is safe regardless of the question. It will be heard on any output carrying the presenter mix.

## Prepare and play

1. Listen to the recording before the show. In either the independent studio or a Windows presenter room, open **备用录音** and choose **选择备用 WAV…**. The panel shows the local filename, duration, waveform and peak. It does not play sound through the desktop, which may be on air.
2. Use a 16-bit PCM RIFF/WAVE file, mono or stereo, 8–48 kHz, 0.25–15 seconds and at most 3 MiB. The controller converts it to 48 kHz mono and rejects a peak below 64 on the signed 16-bit scale. Check stereo phase if a file unexpectedly reads as silent.
3. Leave automatic playback off for manual control. To cover the first synthesis attempt for a local question or announcement, select **本机提问或插播首次合成失败时自动播一次** before loading. Confirm **我已试听并确认这段录音可以公开播出**, then click **确认预载录音**. Loading alone produces no programme audio.
4. Check the active presenter, mixer and outputs. With the role in control and the interaction idle, click **播出备用录音** to use the clip. To cancel a pending recording, click **撤下备用录音**. Closing the panel leaves it armed. When in doubt, clear and load again.
5. Normal interruption and human takeover still work during playback. Handing control back never resumes the recording. Each use consumes the slot even if interrupted or muted. Choose and approve a new clip for any subsequent use.

## When automatic playback applies

| Situation | Result |
| --- | --- |
| Local question or announcement, first synthesis fails, turn still current, approval satisfied | An armed automatic clip replaces the turn once. |
| A clause was already queued or speech has begun | Leave the slot intact to avoid a partial answer followed by an unrelated message. |
| Opening, scripted rundown, audience comment or team cue | Manual recovery only. Wait for the interaction to finish before playing the clip. |
| Recognition or model error, cancellation, expired turn or missing approval | No automatic response. |

The [worker](../apps/media-worker/src/live_voice/backup.rs) checks the session, slot revision, turn and presenter controls before accepting a load or manual play. Clearing checks the slot revision independently so the operator can withdraw a pending recording during a handoff. The worker receives the approved samples over the local control connection. It never reopens the source file. Preloading adds no copy to the scene, rundown or history. Session events identify the turn and activation reason. Playback uses the presenter channel and can be present in recorded output. The failed answer supplies neither spoken captions nor conversation memory.

## Local regression

Run in a dedicated Windows PowerShell session with the matching portable build and FFmpeg. The receiver test requests an unavailable voice and checks a generated tone in two local outputs and the recording before, during and after takeover. The desk tests supply a WAV at the file selection boundary and exercise the approval and playback controls with pointer input. They do not automate the operating system file chooser or measure public platform delivery.

```powershell
cargo test --locked --workspace --lib --bins -- backup_voice:: live_voice::backup::
$env:FFMPEG_BIN = (Resolve-Path target/interop/tools/ffmpeg/ffmpeg-9.0.2-essentials_build/bin).Path
$env:ORANGE_TEST_PROGRAM_WORKER = (Resolve-Path target/portable-0.2.182/orange-media-worker.exe).Path
$env:ORANGE_TEST_MEDIA_WORKER = $env:ORANGE_TEST_PROGRAM_WORKER
$env:ORANGE_OUTPUT_TEST_HOME = (New-Item -ItemType Directory -Path (Join-Path $env:TEMP ([guid]::NewGuid().ToString()))).FullName
$env:LOCALAPPDATA = $env:ORANGE_OUTPUT_TEST_HOME
cargo test --locked --workspace --test interop -- approved_backup_survives_missing_voice_and_obeys_human_takeover --ignored --test-threads=1 --nocapture
cargo test --locked --workspace --bin orange-streaming -- windows_room_can_play_a_reviewed_recording_when_script_synthesis_fails studio_backup_is_single_use_and_stays_private_until_triggered --ignored --test-threads=1 --nocapture
```

See the [receiver checks](../apps/media-worker/tests/interop/voice_backup.rs), [studio checks](../apps/desktop/src/production/tests/host/backup_voice.rs), [room checks](../apps/desktop/src/relay/backup_tests.rs) and [development log](progress.md).
