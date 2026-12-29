# Answer a question with selected products or knowledge

Use **指定资料问答** for an operator's own question or a question heard during a presentation. This works in the independent studio with a presenter in the active scene, and in Windows rooms with a scene presenter or a full-screen character. Recording alone is enough. Use [comment selection](answer-sources.md) when a reply needs a platform connection, viewer moderation or comment history.

## Prepare the answer

1. In **商品与知识**, verify and approve the relevant products, policies and scripts. Save the notebook before starting the show. Choose a local voice. Bring the presenter on air and wait for any pending answer to finish.
2. Open **指定资料问答**. Enter an optional question and choose one to three entries. For example, select a cup and the pickup policy. Search by code, title, alias or fact. Suggestions are never selected automatically. Check the final list even if the search has hidden a selected row.
3. Choose **按资料人工拟答** to write the response without calling a model. The question can stay blank. For a local model draft, enter the question and the installed model name and choose **按资料生成待审回答**.
4. If inference is slow, choose **停止生成，转人工拟答**. A model error opens an empty manual response using the same selection. The generation and original review deadline stay fixed. A late model reply cannot overwrite an operator draft.
5. Compare the draft with the facts on screen. Fill or replace the wording from one of the selected entries. Check the product, variant, price and conditions. The operator is responsible for the final wording. Choose **批准资料答复并播报** to speak it, or **丢弃回答** to reject it.

Approval is required even if continuous questions normally speak immediately. Approved speech and captions can reach all active outputs and recordings. No chat message is sent. Each new question starts with no selection.

## Scope and privacy

Manual preparation sends the approved selection references to the media worker. The local question and edits stay on the operator's desk until approval. Model preparation sends the question, presenter instructions and selected titles and facts to the configured local model. The selection excludes additional keyword matches, scripts, aliases, internal codes and prior dialogue. Neither method adds to the conversation history or consumes a backup recording.

The desk checks the saved approved catalogue against the one frozen at launch. The worker checks the ordered selection and the active presenter at admission and approval. A different visit, renderer, standby revision, handoff or set of materials invalidates approval. Discard the answer and start a new question if necessary. Reconnecting with an unchanged notebook can recover the worker's pending draft before the deadline. The question and unsent desk edits are local to the initiating desk.

Session history records the generation, preparation method and number of selected items under **资料问答**. No viewer answer record is created. The question, draft, original source text and final wording are excluded from the diagnostic event. Keep the notebook, session database and recordings private.

## Reproduce the Windows checks

Use packaged workers, FFmpeg, an installed Mandarin voice and an empty test profile. With a local build, run `cargo xtask package-portable` in a fresh target directory and adjust the worker path. The model fixtures require an unused loopback port 11434. They cannot share it with a running Ollama instance.

```powershell
cargo test --locked --workspace -- guided:: live_voice:: chat::sources::
$env:FFMPEG_BIN = (Resolve-Path target/interop/tools/ffmpeg/ffmpeg-9.0.2-essentials_build/bin).Path
$env:ORANGE_TEST_MEDIA_WORKER = (Resolve-Path target/portable-0.2.181-guided-answers/orange-media-worker.exe).Path
$env:ORANGE_OUTPUT_TEST_HOME = (New-Item -ItemType Directory -Path (Join-Path $env:TEMP ([guid]::NewGuid()))).FullName
$env:LOCALAPPDATA = $env:ORANGE_OUTPUT_TEST_HOME
$env:ORANGE_TEST_LOCAL_DRAFT_FIXTURE = '1'
cargo test --locked --workspace --bin orange-streaming -- chat::tests::studio::guided:: room_guided_reply_survives_a_matching_desk_and_rejects_an_edited_notebook --ignored --test-threads=1 --nocapture
```

The model tests verify the request against a local fixture and exercise success, failure and a delayed reply. They do not evaluate model quality. The audio tests decode local recordings and two RTMP receivers. Physical devices, real accounts and native Mac operation need separate checks.
