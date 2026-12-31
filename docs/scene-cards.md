# Scene cards

In a [Windows room](room-playlists.md), leaving the desk keeps the approved playlist and its linked cards running. Stop the playlist before leaving to cancel them.

A playlist item can show a saved card when its scene reaches the programme. A host can introduce a guest, put a question over a particular shot or display a product note after a demo starts. Each appearance has its own timing. The same scene can return with a different card.

To schedule a scrolling line, set the direction in **信息卡编排**, preview both layouts and save the [deck](card-decks.md). Select the moving card in the playlist and check its direction and delay. A take or override can cut the line short. Allow enough time for the pass. When an approved narration extends the card, the line moves more slowly to finish with the reading.

## Try the room

In 0.2.184 or later, choose **房间管理 → 从示例新建… → 宠物街 · 午后散步** in the independent studio. [Preview and create a new room](starter-rooms.md) without a download. The built-in version adds six draft entries for rehearsal. The file-based route below is still supported.

Download [PetStreet.orange-room](../assets/templates/PetStreet.orange-room) and open Orange Streaming 0.2.104 or later. The room includes four views of one illustration, four [saved cards](../assets/templates/PetStreet.orange-cards) and a single round of scene changes. It needs no camera, microphone, avatar or external service. The questions are scripted. This example does not read comments, reply or connect to the Pet Street app.

1. Open **独立场景制作 → 房间移交 → 选择房间包**. Inspect the file and choose **校验并创建新房间**. Open **宠物街 · 午后散步**. Importing creates a separate room and leaves outputs off.
2. In **录制与推流**, choose local scenes and a recording directory. Review the audio inputs and check that no destinations are enabled. Choose **检查本场设置** and then **确认开始本地录像**. See [local recording](studio-output.md#从本机录像开始) for details.
3. In **场景轮播**, choose **核对轮播…**. Read the four cards, check **已核对全部随场卡片，同意在所有输出中显示** and choose **确认开始轮播**. Leave the separate card rotation off so it does not override these cards.
4. Watch the recording for about 50 seconds. Choose **结束本场**, confirm, then review the recording in **场次与录像**. Repeat with the other orientation to see the alternative crops.

Times below are seconds relative to the first completed take. They assume each next scene is ready on time. Each card starts one second after the new shot is fully on air.

| Scene | Transition into scene | Take complete | Card on screen | Position |
| --- | --- | ---: | ---: | --- |
| 花店门口 | Cut | 0.0 | 1.0–9.0 | Lower |
| 等球的小狗 | Push up, 800 ms | 11.8 | 12.8–22.8 | Upper |
| 花篮旁的小兔 | Push left, 800 ms | 25.6 | 26.6–36.6 | Lower |
| 街角的告别 | Iris open, 800 ms | 39.4 | 40.4–48.4 | Upper |

The playlist completes on the last take. The final card still appears and expires. The last shot and recording continue until you change or stop them.

## Follow the pictures as a human presenter

Open [the four-stop prompter guide](prompter.md#present-the-pet-street-tour) to read one local paragraph per scene. The accompanying [script file](../assets/templates/PetStreet.orange-prompt) is separate from the room and its public information cards. Follow the playlist without enabling narration if the presenter will speak.

## Add narration

Version 0.2.107 or later can [read the four cards aloud](scene-narration.md). Choose the lines during review and confirm speech separately. Without that approval the room still plays the visual cards silently.

## Run a poll in this room

In 0.2.105 or later, try the [Pet Street poll](audience-polls.md#rehearse-in-pet-street). It uses the same four scenes. Start it separately after the scene playlist finishes, or rehearse it on its own.

## Attach a card

- In **信息卡编排**, [prepare and save a deck](card-decks.md#prepare-a-show). A card lasts 3 to 120 seconds. Review the text and both layouts with **预览选中卡**. Viewer comments stay in the [live moderation flow](live-cards.md).
- In **场景轮播**, select **随场信息卡** on the desired item and set a delay from 0 to 3,600 seconds. For timed holds, choose a delay shorter than the hold. The final item in a single round may use a longer delay only when [automatic shutdown](playlist-end.md) is off. A clip may end before a delayed card appears.
- Choose **保存本房间轮播**. The saved deck supplies the content. Reordering cards preserves links. Changing a card's words, colour, position, direction or duration invalidates links to that version unless an identical copy remains. Select a replacement or **不显示** and save again. Changing the scene on an item clears its link.
- Check all linked text at confirmation. Only cards referenced by the playlist go to the worker. Later edits cannot change the confirmed show. The independent deck's gaps and round count have no effect on these timings.

For a [slideshow end condition](slideshow-automation.md), allow enough time for both the incoming transition and the card delay. Advancing pictures manually can shorten the time available for a delayed card.

## Control a running show

| Action | Effect |
| --- | --- |
| Pause and resume the scene playlist | Freeze the delay or current card, then continue from that point. The media and recording keep running. |
| **取消本项卡片** or **撤下本项卡片** | Cancel only this appearance. A late dismissal cannot remove the next card. |
| Start the next take early | Clear the previous card when the take starts. An item that never reaches the programme cannot trigger a card. |
| Show a manual card or run a separate deck | The independent graphic takes priority, including gaps in a rotating deck. A displaced scene card stays cancelled for this visit. |
| Stop or replace the playlist, or enter emergency cover | Clear the current scene card and its timer. |
| Send an independent studio session to the background | Continue the approved scenes and remove all linked cards from this run. Reattaching does not restore them. |

## Storage and playback

The [desktop](../apps/desktop/src/production/playlist/cue.rs) writes version 2 of `.orange-playlist` for linked cards without audio changes. Lists with [playlist audio](playlist-audio.md) use version 3, with or without cards. Each link holds a delay and the lowercase SHA-256 digest of a serialized card specification. The playlist file omits card text. A fingerprint can still identify matching material. Plain lists retain version 1.

For a handoff, opt into **同时移交已保存的卡组和文字原文** and then **包含本房间保存的轮播**. Review the entire saved deck, including cards that do not appear in the playlist. A linked `ORROOM03` file must contain every matching card. Profile backups also include the deck. Card links require at least 0.2.104. Lists with media fades and any rooms or backups that contain them require 0.2.152 or later. Loading a file never grants on-air approval.

The [worker](../apps/media-worker/src/scenes/playlist/cue.rs) prepares both orientations before accepting a linked run. It uses the 48 kHz programme clock and the applied scene version to schedule each appearance. A single decision drives the two layouts. Session history records the visit, action and programme time. Diagnostics omit the wording. Any output recording can show what appeared on air.

## Local regression

The [room test](../apps/desktop/src/scene_studio/transfer/tests/pet_street.rs) imports the committed file into an empty profile and checks that exporting the same inputs reproduces its bytes. Run the regular tests with `cargo test --workspace --locked`.

The [playback fixture](../apps/desktop/src/production/tests/scene_cards.rs) uses a packaged Windows worker, a temporary profile and two local FFmpeg listeners. Use a fresh profile for each case. Both tests import the same room name and expect the first imported room to be number 2. Adjust the FFmpeg location if needed.

```powershell
$env:ORANGE_TEST_MEDIA_WORKER = (Resolve-Path -LiteralPath target/portable-0.2.188/orange-media-worker.exe).Path
$env:FFMPEG_BIN = (Resolve-Path -LiteralPath target/interop/tools/ffmpeg/ffmpeg-9.0.2-essentials_build/bin).Path
$cases = @(
    'shipped_pet_street_room_times_four_cards_after_confirmed_takes',
    'read_the_pet_street_cards_without_a_presenter_or_model'
)
foreach ($case in $cases) {
    $env:ORANGE_OUTPUT_TEST_HOME = (New-Item -ItemType Directory -Path "target/interop/cards-$([guid]::NewGuid())").FullName
    Write-Output "$case $env:ORANGE_OUTPUT_TEST_HOME"
    cargo test --workspace --locked --bin orange-streaming -- "production::tests::scene_cards::$case" --ignored --exact --test-threads=1 --nocapture
    if ($LASTEXITCODE) { throw "Failed $case" }
}
```

Inspect `scene-cards/verified.json` in the silent profile and `spoken-street/verified.json` in the narrated profile. Each report records take and due samples, history and a count of dark pixels over three rows before, during and after each card in the MP4 and both received videos. The checks cover local scheduling and visibility. They do not measure public platform latency.

## Artwork

The built-in OpenAI image generation tool (`image_gen`) created the original 1,254 × 1,254 PNG. The [room package](../assets/templates/PetStreet.orange-room) stores one copy. All eight crops are editable scene settings. The PNG's SHA-256 is `9a8875121b5d0226f5258f9974859cfbd583440d40eaf5b963e71c6b08b17548`.

The generation prompt was

> Use case: illustration-story. Asset type: a single square master illustration for a Pet Street livestream studio template. Make one continuous, inviting street scene at cat-eye height, an original beautifully art-directed gouache and colored-pencil storybook illustration, warm late afternoon in a pedestrian shopping lane, soft golden sunlight and leaf shadows, rounded shapes, rich coral brick, jade green woodwork, cream and tangerine striped shop awning, flowers in painted pots, cobblestones and a distant bend in the lane. This master will be reframed into landscape and portrait video shots. The street should be full bleed to every edge. Four charming, lively animals are the visual focus at different depths, all with clearly separated silhouettes. Upper left area: an orange tabby kitten enjoying the light on a deep flower shop window ledge. Upper right area: a cockatiel with a bright yellow crest perching on the ledge of the neighboring shop. Lower left area: a cream puppy with floppy ears play-bowing beside its red ball. Lower right area: a small white rabbit with two upright ears and a teal neckerchief by a basket of flowers. Give each a readable face with expressive eyes and believable anatomy. Set the pets well inside the frame. One coherent shared background, a gentle feeling of visiting an enchanting neighborhood, enough color contrast to read at thumbnail size. No humans, lettering, text, signs with letters, logos, speech bubbles, borders, panels, grids, graphic overlays, or watermarks.
