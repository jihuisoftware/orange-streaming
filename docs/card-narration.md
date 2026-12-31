# Read live announcements aloud

Use this for a product introduction, an event reminder or a question you wrote for the audience. The independent studio and Windows scene rooms can read timed cards with a local Mandarin voice. The session needs no presenter, model, microphone or chat account. Each new review starts silent.

## Try a Pet Street recording

1. Start a local scene recording with no presenter configured. Check that a Mandarin voice is installed and that **角色语音** reaches the recording. Leave streaming destinations off for rehearsal.
2. Open **信息卡编排**, choose **载入卡组…** and import [PetStreetTicker.orange-cards](../assets/templates/PetStreetTicker.orange-cards). The first page is a still and the next two scroll. Save the list if you want to keep it.
3. Choose **核对整组轮播…**. Review both layouts. On page two select **同意用本机普通话公开朗读此卡正文**. Leave pages one and three unchecked. Check the summary and choose **确认轮播并朗读所选正文**.
4. Listen back to the 30-second recording. Only the second card should be spoken. Its title stays silent. The leftward movement and voice start from that visit's programme clock. The selected body plays once per visit on every round.
5. Review the same list again. The checkboxes start clear. To read a single entry choose **核对单张上屏…**, approve its body and choose **确认单张上屏并朗读**.

For an unscheduled announcement use **直播信息卡 → 编辑上屏文字…**. Enter your own line or copy approved material. Set a duration, select the layout and choose **预览横竖屏**. Check the wording, approve the voice and choose **确认上屏并朗读**. Going back to edit clears the approval. The layout preview itself stays silent.

## Control the voice

- **暂停信息卡** pauses both the rotation clock and the line. **继续信息卡** continues at the next unplayed sample. **提前切到下一张** discards the remaining audio. The next card can have a different voice approval. Gaps stay silent.
- **立即撤下**, a replacement, standby or loss of the room's control lease stops the current card and its audio. A normal scene take keeps an independent announcement running. For a voice that ends on a take or follows an avatar use [scene narration](scene-narration.md).
- The voice uses the presenter channel. Check stream, recording and monitor routing independently. A [clean recording](clean-recording.md) can contain the voice even when it omits the graphic. The card status shows authorization. Check actual sound with the monitor or recording.
- Leave enough display time for the full line and the presenter delay set at confirmation. The worker prepares the voice locally before replacing the current card. If one line runs too long, synthesis fails, or total prepared speech exceeds two minutes, the new request fails as a whole. Shorten the script, increase the duration or select fewer pages. The same three-second freshness check applies to voice and silent submissions. Recheck the programme before retrying.

## Privacy and compatibility

Only the approved public body reaches speech synthesis. Viewer questions, visual replies, polls and indefinite holds stay silent. The worker rejects requests to narrate them. Approval never enters the saved deck, a room transfer or a template. Session history can identify authorized visits without disclosing the spoken words. Video and audio outputs can still contain them.

Use a matching media worker. The desk offers this option when the session advertises `card.read_aloud_version` 1 and the system narrator. A request carries strictly increasing one-based positions in `edit.read_aloud`. A single card uses position 1 even if it came from another page. Without approval the desk omits the field.

## Local checks

Use the test profile, matching packaged worker and FFmpeg described in [card decks](card-decks.md). Use a new profile for the Windows room exercise. Both exercises require a local Mandarin voice.

```sh
cargo test --workspace --locked -- cards::readings:: live_announcement_requires_new narration_selection_follows
cargo test --workspace --locked --bin orange-streaming -- --ignored --nocapture --test-threads=1 spoken_rotation_pauses_resumes room_public_announcement_and_selected_deck_pages
```
