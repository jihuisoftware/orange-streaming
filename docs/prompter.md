# Read a script while presenting

Open **提词器** on the independent studio toolbar or beside **直播中控** in a Windows room. The floating reader works before or during a show. It stays available when the studio output dock is closed. No presenter model, microphone, speech service or active output is required.

**Check the capture area first.** The prompter is drawn on the operator desktop. It has no programme layer. Capturing the studio window, the display containing it or a camera pointed at it can still expose the script. Use a different display or capture a specific application window and check the programme monitor before speaking.

## Prepare the copy

1. Paste or type text. A blank line separates sections. A single line break stays inside a section. The limit is 32,000 characters, 128 sections and 4,000 characters per section.
2. With the editor empty, try **填入宠物街示例**. Alternatively choose **取用本房间节目单** to copy the opening followed by each nonempty segment. Save any pending presenter edits first. This takes a local copy of the words. It does not change the rundown, start playback, repeat a loop, import product facts or trigger gestures.
3. Select **进入提词**. Drag the width of the window, adjust **字号** from 20 to 64 and set **速度** from 4 to 120 displayed lines per minute. The guide marks the reading position. Reflow keeps the line containing the previous line's starting character in view.
4. Select **开始滚动** or click the reading area. Click again to pause. Drag the line slider to seek and pause. **回到段首** rewinds the current section. The last line remains at the guide for a full reading interval before completion.

Closing the reader pauses it. Open it again in the same room to continue. Click the section number in single or continuous mode to jump by first line. A jump pauses scrolling. **返回编辑** returns to the manuscript. Editing the words clears all scene links and the reading position. Clearing the draft requires a second click.

## Save and reopen a script

The reader does not autosave. Before changing rooms or closing the application, select **返回编辑** and save to a new filename. You can also select **复制全文** to copy the text to the system clipboard. Protect the files and any clipboard history as private presenter material.

| Choice | Contents |
| --- | --- |
| **另存提词稿…** | A UTF-8 `.orange-prompt` file with the text, type size, lines per minute, and one saved scene reference per linked section. |
| **另存 TXT…** | Just the UTF-8 text. Use it to edit in a text editor or move the words to a different production. |

1. Choose **打开提词稿…**. Select either file type, up to 256 KiB. Plain text supports a UTF-8 byte order mark and Windows or Unix line endings.
2. Inspect the text, section count and link checks. Click **取消载入** to keep your current copy. Selecting a file alone never replaces the current draft.
3. For a complete restore, **确认载入提词稿** checks each section against the saved scene number and content again. A renamed, missing or changed scene prevents applying the links. If the local editor was still saving, finish the edit and choose **重新核对场景**. Use **仅载入文字** to discard all links and keep the current reading settings. For TXT, choose **确认载入纯文本**.
4. Confirmation replaces the window's previous draft. The reader starts at the first section with scrolling stopped and **单段** selected. Choose **进入提词** and opt into scene following again if needed.

The [version 1 format](../apps/desktop/src/production/prompter/file.rs) is plain JSON. It stores the section number, scene ID and SHA-256 of the saved scene at export time. This matches the scene playlist's content check. The file excludes scene data, device bindings, platform settings, reading position, automatic playback and live commands. Text may itself contain private information. Both save options refuse an existing filename.

## Present the Pet Street tour

1. Choose **房间管理 → 从示例新建… → 宠物街 · 午后散步** and [open a local copy](starter-rooms.md). You can also import [PetStreet.orange-room](../assets/templates/PetStreet.orange-room) as described in [Scene cards](scene-cards.md#try-the-room).
2. Choose **提词器 → 宠物街四站导览** or open [PetStreet.orange-prompt](../assets/templates/PetStreet.orange-prompt). Check that all four sections match. This is a separate script from **填入宠物街示例**, which supplies three unlinked paragraphs for any room.
3. Confirm, enter the reader and choose **跟随切场**. Start a recording and confirm the room playlist separately. The local reader follows the flower shop, dog, rabbit and farewell scenes. Check the public card text separately. Leave narration off when reading the guide yourself. The template does not connect to the Pet Street app or any chat account.

## Choose how to advance

| Mode | Behaviour |
| --- | --- |
| **单段** | Stop after the current section. Choose **上一段** or **下一段** to read another. |
| **连续读稿** | Continue into the next section until the last section ends. |
| **跟随切场** | Display the section assigned to the active scene when the local worker confirms a take. The reader cannot trigger a take. |

Switching modes pauses scrolling. Losing window focus or a long gap between reader updates also pauses scrolling. The speed follows the local reading clock, independent of the encoder frame rate.

## Rehearse with two scenes

1. Save a wide shot and a close-up. In **单段**, use **本段场景** to link the first section to the wide shot. Choose **下一段** and link the second section to the close-up. One saved scene can be assigned to only one section. Choose **未关联** before moving a link to another section.
2. Start a local scene recording, enable **跟随切场** and check the first section. Start scrolling if desired. Select the close-up for preview. The reading position still belongs to the shot on air.
3. Take the close-up. While the worker is switching, the reader waits for confirmation. The next confirmed scene visit resets the linked section to its first line. An already scrolling reader continues on a matching take. A paused reader remains paused. Returning to a previous scene starts that section again.
4. A missing link, an unavailable or stale worker or a standby picture holds the reader. Verify the programme and restart scrolling when ready. Use a manual mode for an external relay or full-screen character. The prompter cannot change microphone routing, take over the presenter or recover a show from standby.

The reader keeps its working copy and cursor in this window. Only an explicit file save or clipboard copy moves the text elsewhere. They do not go to the worker, scene package, recording metadata, team service, diagnostics or background controller. Existing room scripts used for the copy keep their original storage and publication rules.

## Reproduce the local checks

```powershell
cargo test --workspace --locked --bin orange-streaming -- prompter:: dock_resize_keeps_preview
$env:FFMPEG_BIN = (Resolve-Path target/interop/tools/ffmpeg/ffmpeg-9.0.2-essentials_build/bin).Path
$env:ORANGE_TEST_MEDIA_WORKER = (Resolve-Path target/portable-0.2.187/orange-media-worker.exe).Path
$env:ORANGE_OUTPUT_TEST_HOME = (New-Item -ItemType Directory -Path (Join-Path $env:TEMP ([guid]::NewGuid().ToString()))).FullName
$env:LOCALAPPDATA = $env:ORANGE_OUTPUT_TEST_HOME
cargo test --workspace --locked --bin orange-streaming -- --ignored --nocapture --test-threads=1 prompter_tracks_only_live_takes windows_room_prompt_reads_a_local_copy shipped_pet_street_room_times_four_cards_after_confirmed_takes
```

The [studio exercise](../apps/desktop/src/production/prompter/tests/ui.rs) drives the reader, changes preview and takes a scene while recording and sending both orientations on loopback. FFmpeg checks the colour change, uniformity and silence. The [room exercise](../apps/desktop/src/relay/live_tests/prompter.rs) uses a local rundown copy and verifies the cut and diagnostic export. Screen capture of the operator interface and public playback require separate checks.
