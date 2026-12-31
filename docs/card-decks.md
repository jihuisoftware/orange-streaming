# Preparing and rotating live cards

The independent studio and [Windows scene rooms](room-graphics.md#rotate-prepared-cards) can prepare up to 12 cards before recording or streaming. The list belongs to one local room. It works without a model, avatar, chat connection or camera. Run the deck on its own in either desk. Both the independent studio and [Windows rooms](room-playlists.md) let you [attach saved cards to scene playlist items](scene-cards.md). The [live comment editor](live-cards.md) stays separate.

## Try the Pet Street example

Save [PetStreet.orange-cards](../assets/templates/PetStreet.orange-cards) to your computer. In the independent studio choose **录制与推流 → 本机场景 → 信息卡编排**. In a Windows room choose **直播中控 → 场景制作 → 信息卡编排**. Choose **载入卡组…**, inspect the four items and confirm the import. Importing replaces the editable list. Save it to keep it in this room.

The sample alternates upper and lower cards in four colors. Two rounds last 93 seconds, including seven three-second gaps. The text invites participation. It does not connect to chat, send a reply or trigger an avatar.

For a shorter run import [PetStreetTicker.orange-cards](../assets/templates/PetStreetTicker.orange-cards). The opening card stays still for eight seconds. An upper question moves left for ten seconds and a lower invitation moves right for ten seconds. Two one-second gaps bring the total to 30 seconds. These are operator-written prompts.

For an interactive rehearsal choose **宠物街回应卡示例** and save it in a spare room. Use the [matching poll collection](poll-followups.md) to introduce a pet after a vote. Each winning announcement requires fresh approval.

The same example supports [exact keyword responses](keyword-replies.md). A separate, time-limited approval is required for replies. Saving or importing a deck cannot enable them.

To [read selected cards aloud](card-narration.md), start a local scene without a presenter and check the voice box on each desired page during confirmation. Opening the list again clears those choices.

## Prepare a show

1. Add, copy, move or remove cards. Enter a title and body or fill them from an approved room product or knowledge item. This copies text into the editor. Changes to the catalogue do not rewrite an existing card.
2. Choose **信息卡** for a still, **向左滚动** or **向右滚动** for one pass with a fixed title. Set each display duration between 3 and 120 seconds. Choose a gap of 0 to 3,600 seconds. Set 1 to 999 rounds or select continuous rotation. A gap separates consecutive items, including the last card of one round and the first of the next. There is no gap after the final card.
3. Choose **预览选中卡** to inspect both orientations. For a moving message pause, scrub or replay the [shared preview](live-ticker.md) to check the reading speed. This preview cannot start an output. Unsupported characters must be corrected before going on air.
4. Save the room list or export a new `.orange-cards` file. The file includes the complete title and body of every card. It carries no viewer identities, platform credentials, device bindings or launch state. A live chat selection cannot be saved directly as a deck entry.
5. Start recording or publishing. For a single item choose **核对单张上屏…**. For rotation choose **核对整组轮播…**, check each layout using the page controls, then confirm. Rotation starts at the first item. Confirmation replaces the current graphic on all destinations and ordinary recordings. Clean recordings omit the cards. Editing the room list afterward does not alter the running version.

## During rotation

- **暂停信息卡** freezes a moving card exactly where it is, including during entry or exit. A still card stays fully visible during a pause and skips the rest of its current fade on resume. A gap stays blank. Recording, scene playback and audio continue. **继续信息卡** resumes the same position.
- **提前切到下一张** advances once and skips any remaining gap. On the final item of a finite list this ends the rotation.
- **立即撤下** ends the entire list. The show continues. A newly confirmed announcement or viewer question also replaces the rotation. Emergency cover and background handoff clear the whole list. Switching scenes keeps it running.
- Session history records the card number, round, scroll direction when present, action and programme time. The diagnostic log excludes the text. Recorded video and platform caches can contain what viewers saw.

## Storage and transfer

Windows rooms use [a separate SQLite row per room](../apps/desktop/src/room/card_decks.rs). Saves and clears compare the room and revision. Clearing advances the revision so an older window cannot recreate the deleted list. The independent studio uses a file per room.

The [storage layer](../apps/desktop/src/production/chat/cards/deck/storage.rs) reads bounded files, validates each item and uses a temporary file for atomic replacement. Reopening, restoring and importing do not arm a show. Unsaved changes block a room switch and prompt before closing. An unreadable original or concurrent edit prevents replacement. Export the draft to a new file and reopen the room to reconcile the changes.

Profile backups include saved decks. The restore preview shows counts without revealing text. A room handoff excludes the deck by default. Select **同时移交已保存的卡组和文字原文** to include a snapshot of the saved text. The recipient can inspect the list before import. For still cards, a room with a deck requires 0.2.103 or later and scene card links require 0.2.104 or later. Moving cards require a reader and worker that support saved tickers. Older strict readers reject the extra field. Check the receiving computer before transferring a show. Without a deck the exporter retains the previous room format. No deck is embedded in a single scene file.

## Implementation and local checks

The [portable model](../crates/program/src/scene/card/deck.rs) uses a versioned list of timed cards and rejects unknown fields. Version 1 cards can include `"scroll": "left"` or `"scroll": "right"`. A still card omits the field so its existing scene links remain valid. The desk checks the worker's `card.deck_tickers` capability before it sends a moving card. The [worker](../apps/media-worker/src/cards.rs) prepares both images for every card before replacing the current graphic. A single preparation permit bounds the number of concurrent builds. The worker drops text after preparing both images and any approved local speech. The [rotation clock](../apps/media-worker/src/cards/rotation.rs) uses 48 kHz programme samples. Commands carry the active deck ID and a step revision so that a late click cannot affect a later card. The deck identity stays stable across steps.

```sh
cargo test --locked --workspace --lib -- scene::card::deck::
cargo test --locked --workspace --bin orange-media-worker -- cards::
cargo test --locked --workspace --bin orange-streaming -- chat::cards::deck:: card_edits_block card_decks_restore card_deck_is_opt_in
```

The optional Windows test exercises the packaged worker, synthetic messages, an MP4 recorder and two FFmpeg listeners on loopback. Use an empty scratch directory.

```powershell
$env:ORANGE_TEST_MEDIA_WORKER = (Resolve-Path -LiteralPath target/portable-0.2.182/orange-media-worker.exe).Path
$env:ORANGE_OUTPUT_TEST_HOME = (New-Item -ItemType Directory -Path target/interop/card-deck-103).FullName
$env:FFMPEG_BIN = (Resolve-Path -LiteralPath target/interop/tools/ffmpeg/ffmpeg-9.0.2-essentials_build/bin).Path
cargo test --workspace --locked --bin orange-streaming -- production::chat::cards::deck::tests:: saved_tickers_rotate_and_follow_a_scene --include-ignored --test-threads=1 --nocapture
```

The fixture measures two timed rounds at 30 fps, checks the card positions and blank intervals in all three decoded files, then pauses, resumes, advances and covers a continuous rotation. It uses no public channel and makes no claim about actual platform delay.
