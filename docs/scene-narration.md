# Narrating scene cards

In Orange Streaming 0.2.107 or later, a [scene playlist](scene-cards.md) can read selected cards aloud. A recording can have a Mandarin voice-over without an avatar, microphone or model. When a virtual presenter is enabled, its saved voice reads the card and drives the mouth animation.

For manual notices or a rotating list independent of scene changes, use [live announcement narration](card-narration.md).

## Try the four Pet Street shots

1. Download [PetStreet.orange-room](../assets/templates/PetStreet.orange-room). In **独立场景制作 → 房间移交**, choose **选择房间包** and **校验并创建新房间**. Open **宠物街 · 午后散步**.
2. Start a [local recording](studio-output.md#从本机录像开始) with no streaming destinations. Leave the virtual presenter off. Make sure a Mandarin voice is installed and the **角色语音** channel is routed to the recording at a suitable level.
3. Under **场景轮播**, choose **核对轮播…**. Check **朗读全部可用卡片正文** to read every eligible item. To read fewer items, use the numbered checkboxes beside the individual cards. A repeated card can be silent on one appearance and spoken on another.
4. Review each title and body. Only the body is read. Check **已核对全部随场卡片，同意在所有输出中显示** and **确认本次轮播可公开朗读所选正文**. Choose **确认开始轮播**. Speech synthesis runs locally before the first take. If synthesis fails, the current shot stays on air. Check the installed voice or start again with the visual cards alone.
5. Watch the four shots. The card in each one appears one second after the transition completes. The voice follows the card. After the final question, stop the recording with **结束本场** and play it back in **场次与录像**.

This example uses one static illustration, four scripted questions and a single programme clock for both orientations. Narration does not connect to chat, handle votes or generate replies. To collect answers separately, see [audience polls](audience-polls.md).

## Choose the voice and mix

| Setup | Available speech |
| --- | --- |
| No presenter configured | The local default Mandarin voice |
| An enabled speaking presenter | The configured presenter voice on items showing that character. The visible card provides the text. |
| Visual-only character, human takeover or older worker | Keep the visual card. The narration controls are unavailable. |

The **角色语音** fader, mute, timing offset and output routing apply to these lines. Check the recording and streaming mixes separately. A silent mix can still show the card and advance its timer. The audio is synthesized once for each referenced card in a run and reused across rounds and outputs. The media worker does not play it through a separate speaker connection.

## Timing and live controls

- **Normal progress.** A line starts when its card is due after the completed take. If a line outlasts the card or the scene hold, the card and scene remain until the line finishes. A clip can end before a delayed card starts. A natural cut then skips the card. Long readings can extend a round.
- **暂停轮播 / 继续轮播.** Freeze both the delay and the speech position. The on-air media, recorder and output connections continue. Resume at the next unplayed sample.
- **提前切入下一项.** An early take can cut a line short. Cancelling or hiding a card removes that appearance and its audio. A manual graphic, poll or independent card rotation takes priority over the linked card.
- **Competing speech.** An active rundown segment or a manual voice insert has priority. A displaced narration is cancelled for that appearance. It does not resume in the middle of a later sentence.
- **停止本次轮播朗读.** Silence the current and remaining lines in this run while keeping the visual playlist. A completed playlist can still have a delayed or active final card. Its voice can be stopped separately.
- **Takeover and recovery.** Human takeover or a presenter interrupt disarms remaining readings. Returning control does not restart them. Standby and stopping a playlist clear the linked cards and narration. Sending an independent studio session to the background also removes them. In a [Windows room](room-playlists.md) the approved readings continue when the desk closes.

## Approval, storage and history

Permission is limited to the confirmed run. Closing the review or changing the selections clears the speech confirmation. Opening a playlist, importing a room or restoring a backup never authorizes speech. The room, deck and playlist formats are unchanged. Shared decks and rooms containing them still contain the written text.

The [studio](../apps/desktop/src/production/playlist/speech.rs) binds approval to the selected item numbers, session and available presenter. The [worker](../apps/media-worker/src/scenes/playlist/speech.rs) prepares bounded 48 kHz PCM off the frame thread. A stopped or superseded job cannot apply its old audio. The [card controller](../apps/media-worker/src/scenes/playlist/cue.rs) makes the audio and picture decision for a given programme sample. The session log records the run, round, item, action and time. It excludes the words. Any actual recording or platform replay may contain them.

## Reproduce the local checks

The regular suite is `cargo test --workspace --locked`. For the playback fixtures, use a packaged worker, FFmpeg and a local Mandarin voice. Each import uses its own fresh scratch directory. The tests use local recording and loopback only.

```powershell
$env:ORANGE_TEST_MEDIA_WORKER = (Resolve-Path -LiteralPath target/portable-0.2.182/orange-media-worker.exe).Path
$env:FFMPEG_BIN = (Resolve-Path -LiteralPath target/interop/tools/ffmpeg/ffmpeg-9.0.2-essentials_build/bin).Path
$cases = @(
    'production::tests::scene_cards::shipped_pet_street',
    'production::tests::scene_cards::read_the_pet_street',
    'production::chat::tests::studio::narration::'
)
foreach ($case in $cases) {
    $env:ORANGE_OUTPUT_TEST_HOME = (New-Item -ItemType Directory -Path "target/interop/narration-$([guid]::NewGuid())").FullName
    cargo test --workspace --locked --bin orange-streaming -- $case --ignored --test-threads=1 --nocapture
    if ($LASTEXITCODE) { throw "Failed $case" }
}
```

The [Pet Street fixtures](../apps/desktop/src/production/tests/scene_cards.rs) compare silent and spoken runs. Each decodes the local MP4 and both RTMP captures, checks card visibility, measures audio levels before and during each appearance and verifies session events. The [presenter fixture](../apps/desktop/src/production/chat/tests/studio/narration.rs) uses the built-in 2D presenter, a short hold, pause and resume, an automatic take and a human handoff. Its recording verifies silence during the pause and after control returns. These local checks do not establish platform latency, device behaviour or Mac voice quality.
