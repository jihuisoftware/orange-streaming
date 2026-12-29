# Keep a selected comment when model drafting fails

This workflow applies to the independent studio and local Windows presenter rooms. It covers questions selected from a live YouTube or Twitch feed, including [explicit material choices](answer-sources.md). It does not change personal questions, team approvals or normal presenter-free streaming.

[Guided presenter answers](guided-answers.md) also support model failure recovery and manual takeover for a direct operator question with explicit materials.

## During a show

1. Select a comment for model review. A selected question leaves the queue and receives a local number.
2. If the model takes too long, open **观众评论** and click **停止生成，转人工拟答** while the question is still generating. If the model returns an error first, the presenter panel opens an empty manual reply automatically.
3. Check the target, question number, original text and countdown. The deadline includes time spent generating the answer. If a completed model draft reached review first, it remains available for editing. Check the heading before typing.
4. Type a response or fill an approved script or fact. For a question with explicitly selected materials, the fill controls still offer only those entries. A new question cannot inherit this selection.
5. Choose **批准并播报** in the studio or **批准并播出** in the room. Choose **丢弃回答** if time is short or the facts are uncertain. Only approved speech enters the programme. It may reach every active output and recording. No chat message is posted.

The original question may already have reached the configured local model. Switching to manual drafting stops waiting for that request. It does not submit a second question or consume the [backup recording](backup-voice.md). If no model should receive the question, choose [人工拟答](operator-replies.md) from the outset.

## State and history

The [worker](../apps/media-worker/src/live_voice/draft.rs) serializes the transition with model completion, approval and cancellation. The generation, selection number, connection and original timeout stay fixed. A late reply cannot replace a manual edit. Review requires the original live connection and the local desk's matching selection. The normal rules for withdrawal, channel loss, presenter handoff and expiry still apply. A lost connection requires a new selection.

[Session history](../crates/sessions/src/answers.rs) distinguishes an operator who stopped generation from a model error. The export uses `model_to_operator` and `model_error_to_operator` respectively. Direct manual and successful model drafts keep the existing `operator` and `model` values. A recovered selection has one history row and at most one approved recording interval. The recovery record contains the session, generation and reason. Neither viewer text nor draft content is copied into it.

## Windows regression

Use a dedicated test profile with a local Mandarin speech voice, FFmpeg and the matching portable directory. The two ignored tests reserve the local model port for an isolated HTTP fixture. The fixture refuses to start if another service owns that port. It accepts only the synthetic model name. Never run the fixture during a show.

```powershell
cargo test --locked -p orange-sessions -p orange-streaming -p orange-media-worker -- draft_recovery redirect_preserves_identity only_the_live_owner
$env:FFMPEG_BIN = (Resolve-Path target/interop/tools/ffmpeg/ffmpeg-9.0.2-essentials_build/bin).Path
$env:ORANGE_TEST_PROGRAM_WORKER = (Resolve-Path target/portable-0.2.181/orange-media-worker.exe).Path
$env:ORANGE_TEST_MEDIA_WORKER = $env:ORANGE_TEST_PROGRAM_WORKER
$env:ORANGE_TEST_LOCAL_DRAFT_FIXTURE = '1'
$env:ORANGE_OUTPUT_TEST_HOME = (New-Item -ItemType Directory -Path (Join-Path $env:TEMP ([guid]::NewGuid().ToString()))).FullName
$env:LOCALAPPDATA = $env:ORANGE_OUTPUT_TEST_HOME
cargo test --locked -p orange-streaming --bin orange-streaming -- failed_comment_model_keeps_question_for_manual_review operator_takes_pending_model_draft_without_losing_the_selection --ignored --test-threads=1 --nocapture
```

The [studio case](../apps/desktop/src/production/chat/tests/studio/picked.rs) returns HTTP 500 for the model request. The [room case](../apps/desktop/src/relay/comments/tests/live.rs) holds the request open and uses a pointer click to stop generation. Both use synthetic chat events, check the approval workflow and decode two loopback outputs and a local recording. This verifies recovery from a failed request without diagnosing the cause of a particular model service failure. Real accounts and listening tests remain separate.
