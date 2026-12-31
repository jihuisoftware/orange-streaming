# Voice questions in local broadcasts

In the independent studio from 0.2.156 and Windows rooms from 0.2.157, holding F8 or the question button requests [mute locks](input-mutes.md) on the programme microphone and system sound. This lets an operator ask a presenter a question without sending those live inputs to the audience, local recording or programme monitor during capture. It also works with recording alone.

The [operator history setting](answer-history.md) applies to automatic voice submissions as well as typed questions. A change invalidates an earlier speech request.

See [presenter answer timing](question-timing.md) for separate text and voice percentiles, draft preparation and operator review intervals.

## Windows rooms

Choose a full-screen avatar or bring a presenter layer into a scene. The model selection starts with the rehearsal model. Use **直播问答模型 · 可选预热** before launch or **直播问答** during output. The **读取本机模型** and **预热模型** buttons query the local service. Warm-up sends the model name and runtime options without a question. It can take longer than a warm reply. The service can unload an idle model. Ordinary broadcasts do not need a model.

Live questions now default to draft review, even when a model was selected during rehearsal. Choose the question microphone explicitly. Leave the question box empty and opt in to automatic submission if desired. Room answer approval is still enforced. Monitor playback is paused while arming and collecting the question. Resuming playback uses the saved local gain and leaves input locks alone.

The [room adapter](../apps/desktop/src/relay/voice.rs) checks the session and the live presenter. The media worker accepts a full-screen question only for scene version zero and the currently rendering process. For a layer it checks the active scene and renderer together. A pending cut, new speaker, stale state, emergency standby or human takeover prevents a late question from being submitted. Keep the desktop and media worker on the same version.

[Windows room instructions](../packaging/windows/studio.md#在房间中向角色提问)

## Operator workflow

1. Bring the presenter on air. Open **本机模型问答** in the independent studio or **直播问答** in a Windows room, click **读取提问麦克风** and choose a device. Use matching desktop and worker versions.
2. Hold **按住提问 · F8** or F8. **Wait for the question input meter before speaking.** The media worker must confirm a block mixed with both programme inputs locked. When a presenter is speaking, the desk also waits for the interrupted turn to stop. Releasing early, losing focus or waiting more than three seconds cancels capture. The input locks may already have taken effect.
3. Release to transcribe. By default, review or discard the local draft. The separate automatic submission option skips draft review. It does not bypass presenter answer approval. If a script was interrupted, resume it explicitly.
4. **The two mute locks stay on.** After the question, review the desired gain and sends and release each input separately in the live controls. The locks persist through a device switch, standby and reconnect. Ending the programme clears them.

### Keep the current mix for one question

If the audience should hear the programme microphone or system feed, select **仅下次提问保留节目输入** before pressing the button. This leaves the live routes, gains and existing mute locks alone for one gesture. The next question defaults to both locks again. Verify the option after a change of scene, presenter, device, mix or focus. An older worker without the protection protocol requires an explicit choice to retain the current mix or you can continue with text.

### What remains audible and visible

The scene picture, media files, test tone and other content can continue. Muting programme inputs does not stop the devices themselves. Previously buffered audio can still reach a receiver. The dedicated question recording is used for local transcription. If a question is submitted, the presenter's answer or subtitles may disclose its contents. Capturing the studio window could also show the draft. The original rehearsal controls, external relays and scheduled team shows keep their own workflows.

## Worker and desktop checks

The [desktop](../apps/desktop/src/production/host/controls/dictation.rs) binds each held gesture to the session, scene, renderer, handoff, standby and dialogue state. A private gesture asks the [media worker](../apps/media-worker/src/main.rs) to reserve the input controls. A competing gesture cannot interrupt a protected turn. The [mixer](../apps/media-worker/src/mixer/mutes.rs) issues a ticket and queues both locks. The first complete audio block processed after the request supplies its sample position. A block already in progress cannot confirm a new ticket.

The recorder starts only after the acknowledgement and a matching reading arrive. A superseded ticket, an invalid binding or a loss of protection discards late results. An active reservation prevents both unlock operations. Cancelling or completing the local task releases the reservation. If the desktop disappears, the worker lets the reservation expire after 45 seconds. Expiry only makes manual release available. The locks remain. Session exports contain lock events and programme times without the device IDs or the question PCM.

## Windows room regression

Run the local regression setup below through the environment settings first. Use a separate scratch directory for the room database and recordings. The test checks that the scratch directory and the Windows application data override match. The override is limited to this PowerShell session and restored after the run.

```powershell
$prior = $env:LOCALAPPDATA
$env:ORANGE_OUTPUT_TEST_HOME = (New-Item -ItemType Directory -Path (Join-Path $env:TEMP ([guid]::NewGuid()))).FullName
try {
    $env:LOCALAPPDATA = $env:ORANGE_OUTPUT_TEST_HOME
    cargo test --locked --workspace --bin orange-streaming -- protected_questions_in_native_and_scene_rooms --ignored --test-threads=1 --nocapture
} finally {
    $env:LOCALAPPDATA = $prior
}
```

The [room exercise](../apps/desktop/src/relay/voice/tests/live.rs) connects the Windows room manager to a packaged worker, a local RTMP receiver and an MP4 recorder. Each built-in presenter runs once full-screen and once in a scene. The fixture warms the installed model, keeps the original mix for one manual draft, discards it, then interrupts a spoken line and asks a protected question. The approval policy alternates. It checks the frozen review mode, stale submissions, attempted unlocks, presenter audio and the continued stream connection. No physical audio input is used.

## Local regression

The ordinary tests require no physical microphone or model.

```powershell
cargo test --locked --workspace -q -- question_input input_mute dictation::tests::
```

For the Windows integration exercises, use a local copy of FFmpeg, the installed Mandarin speech and recognition components and an already installed model served by Ollama on loopback. Change the example model name to match the local installation. Use a fresh scratch directory for each run.

```powershell
cargo xtask package-portable
$env:FFMPEG_BIN = (Resolve-Path target/interop/tools/ffmpeg/ffmpeg-9.0.2-essentials_build/bin).Path
$env:ORANGE_TEST_MEDIA_WORKER = (Resolve-Path target/portable-0.2.182/orange-media-worker.exe).Path
$env:ORANGE_TEST_PROGRAM_WORKER = $env:ORANGE_TEST_MEDIA_WORKER
$env:ORANGE_TEST_NATIVE_EVIDENCE = (New-Item -ItemType Directory -Path (Join-Path $env:TEMP ([guid]::NewGuid()))).FullName
cargo test --locked --workspace --bin orange-media-worker -- question_input_locks_are_audible_only_after_separate_releases --ignored --test-threads=1 --nocapture
$env:ORANGE_OUTPUT_TEST_HOME = (New-Item -ItemType Directory -Path (Join-Path $env:TEMP ([guid]::NewGuid()))).FullName
$env:ORANGE_TEST_NATIVE_MODEL = 'gemma4:26b'
$env:ORANGE_TEST_DESK_THREADS = '12'
$env:ORANGE_TEST_F8_RTMP = '1'
$env:ORANGE_TEST_F8_SERIES = '0'
cargo test --locked --workspace --bin orange-streaming -- release_dispatches_once_and_review_stays_mandatory --ignored --test-threads=1 --nocapture
```

- The [mixer exercise](../apps/media-worker/src/recording/tests/pressure/inputs.rs) starts two synthetic inputs. The microphone feeds two RTMP outputs and system sound feeds the MP4. After live switching, the question request mutes both. The test tries to release each while protected, ends the reservation and then releases the system feed and microphone separately. It compares decoded 600 ms windows with the intended input states.
- The [desktop exercise](../apps/desktop/src/production/tests/host/push_to_talk.rs) uses an in-memory Mandarin prompt in place of physical capture. For each of the three built-in presenters it checks one explicit keep-mix gesture, discards that draft, submits a protected question, interrupts a spoken line and submits a protected question requiring review. In this short loopback mode it checks the recorded and received audio during the holds and at the start of the answers.
- These checks cover different parts of the path. Physical input latency and leakage, remote viewer playback, long-series performance and Mac hardware need separate trials.

[Windows instructions](../packaging/windows/studio.md#独立窗口按键语音提问) · [Session audio](sound-desk.md) · [Measured results](progress.md)
