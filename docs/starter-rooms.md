# Start with a built-in room

Open **Orange Streaming 独立工作台** or run `orange-streaming.exe --scene-studio --output` with the matching Windows portable build. On the Mac development build, open the independent studio. The examples ship in the desktop executable. Previewing them needs no network, model, account or input device.

## Choose a starting point

The Pet Street example also has a [three-question poll collection](poll-collections.md). Open **投票题单 → 宠物街题单示例** before starting a recording to practice choosing the next shot with simulated votes.

| Room | What you get | Try this first |
| --- | --- | --- |
| **宠物街 · 午后散步** | Four crops of a single street illustration, four public information cards, a linked playlist and six draft reference entries | Open the [four-stop prompter guide](prompter.md#present-the-pet-street-tour) and follow the confirmed scene changes. Rehearse [a viewer poll](audience-polls.md) separately. |
| **商品讲解 · 雾青水杯** | Three editable title boards made with native shape and text layers, three cards, a linked playlist, a presenter script and two draft reference entries | In **提词器** choose **取用本房间节目单**. Try presenting the sample without a virtual presenter. |
| **转场练习 · 角落缩放** | Two test layouts and a five-step [corner zoom tour](corner-zooms.md) | Scrub both orientations in transition rehearsal, then try the playlist on a recording. |

The product is fictional. Check the facts, card wording and scene text before any public use. The Pet Street example has static art and works offline. No app link, chat connection or automatic reply is configured.

## Preview the sample product

These are the first scene's built-in previews. The same layers put the product beside the headline in landscape and below it in portrait, leaving the lower area for a separately approved card.

| Landscape | Portrait |
| --- | --- |
| ![Wide product layout with a teal cup at the right](evidence/windows-0.2.184-product-wide.png) | ![Tall product layout with a teal cup below the title](evidence/windows-0.2.184-product-tall.png) |

## Create and open a copy

1. Choose **房间管理 → 从示例新建…** or **房间移交**. Select a room under **从内置示例新建**. Click the scene names to compare the wide and tall previews. The stills show the scene before any timed card or transition. Return to the list to compare another example.
2. Expand **房间内容与轮播详情** to inspect cards, scene order and holds. Check the new room name. A previously used title gets a suggested suffix. You can change it. Click **校验并创建新房间**. Wait for the new room number. The original room stays open.
3. Choose **在房间管理中打开…**. Save any temporary prompter text before leaving the previous room. Review the switch and select **确认切换**. If an output or unsaved edits prevent switching, finish that work or use **新窗口打开**.
4. Choose a recording folder and MP4. Confirm that there are no destinations. Check the show settings and start recording. Open **场景轮播**, review the list and confirm it separately. For linked information cards, check and approve the public text. Leave narration off for silent rehearsal.
5. End the show and inspect the file in **场次与录像**. Configuration changes in the new room do not modify the embedded example. Editing scenes or cards can invalidate the saved playlist references. Recheck them and save a new list.

## Scope and storage

The gallery uses the [same validation and installation path](../apps/desktop/src/scene_studio/transfer.rs) as file-based room handoff. It renders static previews in temporary storage. Installation checks the content again and publishes a new catalog entry only after staging the files. Identical image originals share the existing content store. The examples carry no platform destinations, device bindings, active voices or approved material. Review draft entries individually before using them for replies.

The existing [Pet Street room file](../assets/templates/PetStreet.orange-room) is still available for manual transfer. The built-in option also imports [the accompanying reference sheet](../assets/templates/PetStreet.csv) as drafts. Choosing an external room file imports its own contents.

## Local checks

Run `cargo test --workspace --locked --bin orange-streaming -- scene_studio::transfer::starters` to exercise preview, creation, cancellation, repeated names, stale confirmation and reopening. Use a disposable profile and the [scene card checks](scene-cards.md#local-regression) for a local recording and two loopback receivers. Real platform delivery and device setup require separate checks.
