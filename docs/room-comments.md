# Moderating comments in a Windows room

Orange Streaming 0.2.158 brings the YouTube Live and Twitch inbox to local Windows rooms. The independent studio and the Windows room desk share collectors, duplicate filtering, moderation events, shortlists and answer review. A room can run without a presenter or a local model.

## Connect and moderate

1. Choose the platform for each destination before starting. Once the target is sending, open **观众评论**. Follow the [channel authorization steps](../packaging/windows/platforms.md). Use only a channel you are authorized to manage. A streaming key does not provide chat access.
2. Select a target and verify its YouTube video ID or Twitch channel. A room supports two destination slots. If only the second one is configured it keeps its original number. The desk merges messages without merging provider identities.
3. Filter by target, name or text. Use **加入候选** to keep questions near the top and **只看候选** to focus on them. The desk holds up to 80 pending comments per source and [20 shortlisted questions](comment-shortlists.md) in total. A question expires after ten minutes. The optional pace filter limits repeated messages from the same account.
4. Check each channel's status separately. You can [watch the selected platform](platform-watch.md) while the comment panel is collapsed. Disconnecting one collector leaves the other collector and the video outputs running. Platform status and connection progress cannot establish what viewers heard or saw.

Use [多人同问](repeated-questions.md) to rank matching questions across both targets or within the current filters. Choose **查看原文** before taking an action.

A local scene can [respond to exact keywords](keyword-replies.md) after the operator reviews the fixed response cards. A reconnect ends that approval.

Reading and sorting a comment does not request a response. From 0.2.159 a [Windows scene room](room-graphics.md) also supports moderated on-screen questions and polls.

Use [屏蔽此观众…](viewer-mutes.md) to remove one account’s questions and request withdrawal of its current selection. This is local to the connected chat. A platform ban is separate.

## Answer with a presenter

Bring the full-screen presenter or an avatar layer on air. Wait for the presenter to finish any current answer and for the selected stream connection to be healthy.

- **人工拟答** opens a blank answer. Write the line or choose an approved script from the room. This path needs a speech voice and no language model.
- **生成待审回答** sends the selected question to the local model. The operator can choose the model warmed in the room controls. A viewer question does not inherit the operator's conversation or update it. [Switch to manual drafting](draft-recovery.md) while generation is pending. If the model reports an error, review starts with a blank answer.
- **指定资料…** binds one to three approved entries to this question. Check the facts before approving. If a reopened room has different material, the desk cannot offer its new catalogue for this broadcast. Existing automatic matching still uses the copy frozen at launch.

Check the target, selection number, original comment and proposed text. Choose **批准并播出** or discard the answer. Approval is required even if operator questions can play immediately. The reply can reach all active outputs and recordings. The app does not post a message to the platform.

A removal or ban invalidates the local review. An output change also invalidates it. The worker checks the selected connection before approval and throughout playback. An operator can interrupt the presenter if a withdrawal cannot be confirmed. Closing the desk disconnects its collectors and requests cancellation of local selections. On reattachment, reconnect the feeds. Another controller cannot approve an earlier draft without the original local selection and the matching acknowledgement.

### Confirm a withdrawal

With matching 0.2.191 or newer workers and desks, [the selecting desk renews each local answer](comment-watch.md) through approval and speech. A removal requests an immediate stop. If the desk disappears, the worker cancels the answer after five seconds without renewal. Check the selection number and local stop time in the inbox.

### Recovering after a lost YouTube page

If the collector loses its position, check [which comments are eligible again](comment-recovery.md). The current selection on that source is withdrawn. Reconfirmed questions need new operator actions. Other chat sources and the publishing connections stay independent.

## Identity and history

The [room adapter](../apps/desktop/src/relay/comments.rs) sends selections and withdrawals in order over the authenticated local control connection. A room uses the exact output slot name, such as `output-2`. An independent studio selection continues to use `target-2`. Both carry a session-local sequence and the original connection. The [worker](../apps/media-worker/src/live_voice.rs) owns the high-water mark so reattaching a desk cannot reuse an old number. A late removal for one selection cannot cancel another.

The [history store](../crates/sessions/src/answers.rs) uses the actual destination in that session. It keeps the selection number, connection, state, chosen slots, manual or model origin and the programme span for a completed reply. The answer log omits raw comments, provider IDs, author names, model prompts and drafts. Spoken words and captions can still be present in recordings.

## Local regression

Run in the Windows workspace with the packaged workers, FFmpeg and FFprobe. The ordinary fixture uses only a scene and a local receiver. The manual and model fixtures need a local Mandarin voice. The last test also needs an existing local model served by Ollama on loopback. Adjust the example paths and model to your installation.

```powershell
cargo test --locked --workspace -q -- room_comments production::chat::
cargo xtask package-portable
$env:FFMPEG_BIN = (Resolve-Path target/interop/tools/ffmpeg/ffmpeg-9.0.2-essentials_build/bin).Path
$env:ORANGE_TEST_MEDIA_WORKER = (Resolve-Path target/portable-0.2.182/orange-media-worker.exe).Path
$env:ORANGE_TEST_NATIVE_MODEL = 'gemma4:26b'
$prior = $env:LOCALAPPDATA
try {
    foreach ($test in @('room_comments_only_second_destination_without_a_presenter',
                        'room_comments_manual_approval_and_withdrawal',
                        'room_comments_model_review_and_materials')) {
        $env:ORANGE_OUTPUT_TEST_HOME = (New-Item -ItemType Directory -Path (Join-Path $env:TEMP ([guid]::NewGuid()))).FullName
        $env:LOCALAPPDATA = $env:ORANGE_OUTPUT_TEST_HOME
        cargo test --locked --workspace --bin orange-streaming -q -- $test --ignored --test-threads=1 --nocapture
        if ($LASTEXITCODE) { throw "Room test failed $test" }
    }
} finally {
    $env:LOCALAPPDATA = $prior
}
```

The [fixture](../apps/desktop/src/relay/comments/tests/live.rs) supplies synthetic provider events at the feed receiver. It uses actual pointer input in the shared inbox and room review panel, a packaged local worker, FFmpeg listeners and MP4 recording. The two hosted runs use a full-screen presenter and a presenter layer. They cover a duplicate, a removal, a late withdrawal, a different desk, a changed link, explicit material review, reconnection and disabling the selected output. The approved test line is fixed for both runs. These exercises do not authenticate with either platform or validate a live viewer endpoint.

[Windows operator guide](../packaging/windows/studio.md#在房间中处理观众评论) · [Development results](progress.md)
