# Choose answer sources for one viewer question

Orange Streaming 0.2.130 lets the operator choose one to three approved products or knowledge entries for a single comment in the independent studio. Use this when a question such as “How much is this one?” could refer to several items. From 0.2.158 the [Windows room desk](room-comments.md) also supports this choice when the local catalogue matches the broadcast. The choice expires with the selection. The next question starts without those choices.

To revise prices or product descriptions before the next show, [compare a catalogue update](catalogue-updates.md). An answer in an existing session continues to use the catalogue frozen at launch.

For a question typed by the operator without a chat account, open [guided presenter answers](guided-answers.md). Source binding and human approval also apply there.

## At the desk

1. Before launching the show, review and save products and knowledge in **商品与知识**. Put verifiable information in the facts field. A script can provide suggested wording for a human editor. Enable a virtual presenter and bring the character on air.
2. In **观众评论**, connect a supported [YouTube Live or Twitch chat](../packaging/windows/platforms.md#独立工作台的观看核验与评论). On the intended row choose **指定资料…**. Check the destination and original question.
3. Search by code, title, alias or fact. Direct matches appear first with **相关**. No entry is checked automatically. The final list below the search remains visible when a filter hides a checked row. Pick one to three entries, for example a cup and the delivery policy. **清除选择** empties the list. **取消选资料** returns to the inbox without spending a selection number.
4. Choose one of the two drafting methods below. Neither action starts speech. While reviewing, compare the original comment with the displayed facts and edit the draft as needed. Only approve a price, variant or promise you have verified. A model can make mistakes even with carefully selected material.
5. Choose **批准并播报** or **丢弃回答**. Approved speech can reach all programme outputs and recordings. The application does not post a reply in chat. After the show, open **场次与录像 → 评论选答与回看** and expand **本条选答指定的资料** to see what the operator supplied. Use the [recording](recording-highlights.md) or [answer replay check](answer-replay.md) to confirm what viewers heard.

| Control | Inputs and review |
| --- | --- |
| **按指定资料人工拟答** | The editor starts empty. Write the reply or fill facts or scripts from the chosen entries. The original comment and edits stay on the desk until approval. The media worker receives the approved wording for speech. No model runs for this turn. |
| **按指定资料生成待审回答** | Set an installed local Ollama model in the chat panel. It receives the original question, presenter instructions and the selected titles and facts. The catalogue lookup does not add keyword matches, aliases, codes or script fields. It receives no earlier conversation. The completed draft waits for review. |

The standard [manual and automatic matching paths](operator-replies.md) remain available. The picker requires approved entries from the launch notebook and a compatible worker. A reattached desk offers material shortcuts only when the approved notebook matches the worker's launch digest. A different local catalogue cannot replace that snapshot. See the [Windows guide](../packaging/windows/studio.md#为单条评论指定资料).

## Selection and isolation

- The [picker](../apps/desktop/src/production/chat/sources.rs) binds to the pending row, session, destination connection, chat subscription, scene, renderer, standby state and presenter revision. Withdrawal, expiry or a change to that binding clears an open picker. A busy control queue leaves the row and choices available for retry.
- A [source selection](../crates/program/src/materials.rs) carries ordered zero-based positions and a SHA-256 digest over the positions and reviewed entries. The digest detects a mismatch with the frozen catalogue. The authenticated worker independently requires a supported, sending comment destination and checks approval, bounds, uniqueness and content before claiming a turn. A mismatch rejects the request without falling back to automatic lookup.
- The [voice controller](../apps/media-worker/src/live_voice.rs) requires review for every viewer turn. The [dialogue adapter](../crates/dialogue/src/lib.rs) keeps explicitly selected questions out of streaming speech and conversational memory. The desk verifies the returned slots and, for a model answer, the worker's reported reference codes before offering approval. Normal deletion, disconnect and interruption handling still applies.
- The [local answer journal](../crates/sessions/src/answers.rs) stores only the chosen positions with the original selection. History resolves them against the session's existing frozen rundown. Older answers have no explicit selection. The new mapping is omitted from diagnostic exports. The local history database and its backups contain the show's materials. Keep them private.

## Local regression

Use the workspace root. The default tests require no chat account or model. The explicit Windows fixtures use generated provider events, local Mandarin speech and two FFmpeg receivers. The model fixture also requires a running local Ollama service and an installed model. The example names the model used in development.

```powershell
cargo test --workspace --locked --lib -- picks_bind explicit_sources
cargo test --workspace --locked --bin orange-media-worker -- source_bound_questions
cargo test --workspace --locked --bin orange-streaming -- production::chat::sources:: source_history_uses
cargo xtask package-portable
$env:ORANGE_TEST_MEDIA_WORKER = (Resolve-Path target/portable-0.2.182/orange-media-worker.exe).Path
$env:FFMPEG_BIN = Split-Path -Parent (Get-Command ffmpeg.exe).Source
$env:ORANGE_OUTPUT_TEST_HOME = (New-Item -ItemType Directory -Path "target/answer-sources-$([guid]::NewGuid())").FullName
$env:ORANGE_TEST_NATIVE_MODEL = "gemma4:26b"
cargo test --workspace --locked --bin orange-streaming -- production::chat::tests::studio::manual::picked:: --ignored --nocapture --test-threads=1
```

The [fixture](../apps/desktop/src/production/chat/tests/studio/picked.rs) includes a conflicting alias, a draft entry, a selected product and one policy. It checks a stale source request, the original question and facts on screen, mandatory approval, voice on both canvases, recording, history and redaction. The model check also verifies the expected product and price in the generated reply. A successful sample cannot establish general answer accuracy or real platform delivery.
