# Scroll a live notice, question or reply

Use a live ticker in a local scene in the independent studio or a Windows room. It works during recording, streaming or both. The fixed label identifies the message while the body crosses the picture once. No presenter, speech service or model is required.

![A live notice halfway across a landscape programme](evidence/live-ticker-landscape.png)

[Portrait view at the same programme sample](evidence/live-ticker-portrait.png) · These examples use a manually entered notice with the [Moonlight waiting scene](layer-shadows.md). We hid its opening reminder and moved the portrait title below the ticker. Check the placement against your own scene text before going live.

## Review the message

1. Start a local scene. In **直播信息卡**, choose **编辑上屏文字…** for a notice. Optionally fill the editor from approved product or knowledge material. In **观众评论**, use **编辑上屏** to prepare a question or **回复上屏** for a visual reply. Try [simulated comments](comment-rehearsal.md) before using a real channel.
2. Select **向左滚动** or **向右滚动**. For a static message select **信息卡**. Check the public wording, color, upper or lower position and duration. The title stays still. Remove private details and links from the body.
3. Choose **预览横竖屏**. Both previews use the same timeline. Use **暂停预览**, drag the timeline to inspect the start and end, then choose **继续预览** or **重播预览**. Use **返回修改** to change the copy, duration or direction. Previewing never sends a card.
4. Confirm display or replacement. Look for the selected direction and remaining time in the live controls. **立即撤下** removes the current message early.

A manual ticker lasts 3–120 seconds. A selected question or reply lasts 3–30 seconds and retains its fixed source label. Longer text travels faster for the same duration. Leave enough time to read it on the wider layout. The two orientations start and finish together. Travel direction does not reverse the order of letters.

## Output and privacy

- The ticker shares the [live card](live-cards.md) slot. Replacing an open poll can cancel voting. Entering standby withdraws the message. A card already visible can continue across a scene change.
- The body is limited to 72 characters. The worker validates the source and reply type, prepares both layouts off the frame thread and advances them with the 48 kHz programme clock. It never writes a message to a platform. Manual timed announcements support [optional narration](card-narration.md). Viewer requests and replies stay silent.
- Moderation and renewal checks remain active. A withdrawn message, a lost source or an expired controller lease can remove a viewer-linked ticker early. A room also requires renewal for a manual notice. Session history identifies the source class, direction and action. The live card event excludes the words, viewer name and platform message ID.
- Normal recordings and all public layouts contain the ticker. A [clean recording](clean-recording.md) excludes it. To reuse an operator announcement, prepare it in a [saved deck](card-decks.md) and optionally [link it to a scene](scene-cards.md). Moderated questions and replies stay in the live editor. External packet relays and polls keep their existing behavior. Use a matching worker to enable scrolling. For a persistent scene layer see [scrolling text](scrolling-text.md).

## Verify locally

Run `cargo test --workspace --locked -- live_ticker`. For the packaged tests use the isolated profile, matching media worker and FFmpeg from [the live card guide](live-cards.md).

```sh
cargo test --workspace --locked --bin orange-streaming -- --ignored --nocapture --test-threads=1 live_ticker
```

The studio fixture measures glyph positions on two local RTMP receivers and checks a clean MP4 at 25 and 30 fps. The Windows room fixture clicks through a practice question, previews both directions and verifies withdrawal. The providers are simulated.
