# Scripted presenter gestures

In 0.2.146 a presenter can greet, blink or end a gesture at chosen points in the room opening and each spoken item. A manual gesture has priority. The feature works with the existing speech and presenter lanes. Ordinary scenes, input relay and manual presenter controls do not require a script.

[Reuse a programme](programme-versions.md) to bring the gestures and words of selected items into another draft. Check the duration again with the new presenter.

## Prepare the next show

1. In the studio presenter notebook or a Windows room, write the opening and programme text. In a team draft, expand **编辑团队节目单和动作** and use **保存团队草稿** before booking. Update the service, clients and all nodes to 0.2.146 before using these fields. The current team service uses [schema 25](team-alerts.md).
2. Open **开场词形象动作** or **本段形象动作**. Add a greeting, blink or stop. Drag the offset or enter an integer in milliseconds. Each section accepts up to eight marks, from 0 to 3,600,000 ms inclusive, in ascending order with at least 40 ms between marks. The editor constrains each time to its neighbours.
3. Record locally and review the picture. The greeting duration and available actions depend on the [loaded presenter](presenter-gestures.md). A stop ends the active automatic gesture early. An unsupported action leaves the narration running. Muted layers, cropping and other graphics can hide a valid gesture.
4. Check the most recent outcome in the live controls. Opening and segment marks stay with the draft when saved. The current show or an existing booking keeps its frozen version. Reordering a segment, restoring it after deletion or [updating its script from a catalogue](catalogue-updates.md) keeps its offsets. Recheck the timing when the words or voice change.

For example, this rundown starts a greeting at the first frame of the room opening. During the next item it ends the greeting after 600 ms and blinks after 1.2 seconds. The opening text belongs to the enclosing presenter configuration.

```json
{
  "opening_gestures": [{ "at_ms": 0, "action": "greet" }],
  "items": [
    {
      "title": "Garden",
      "text": "Welcome to the garden. Let’s meet the animals.",
      "gestures": [
        { "at_ms": 0, "action": "greet" },
        { "at_ms": 600, "action": "stop" },
        { "at_ms": 1200, "action": "blink" }
      ]
    }
  ]
}
```

Empty tracks are omitted on save. A marked opening can play by itself, even when the list is empty. A blank opening consumes no time. List looping skips the room opening.

## How playback resolves an action

- Offsets use the visual cursor of the current speech segment, shared with mouth motion and captions. The first frame at or after the offset triggers the mark. At 25 fps, 451 ms falls on the frame at 480 ms. Audio delay still applies to the sound. Both programme canvases share one decision.
- A mark beyond the final visual frame has no effect or receipt. A pause, insertion or handoff interrupts an automatic action. Continuing from the same cursor keeps future marks. Jumping into the same item again or repeating an item creates a fresh visit. A new valid automatic gesture can replace an earlier one.
- An active or newly requested manual gesture wins over automatic actions, including stop marks. The worker consumes the skipped mark once. Use the [live controls](presenter-gestures.md) to end a manual action. Cover, presenter loss and scene changes can cancel a gesture.
- A [replacement team node](team-programme.md) omits the room opening. When the operator restarts from an item, the node follows that item's marks from its beginning. Updating the room draft after booking cannot change the running schedule.

The latest `gesture_cue` reports the one-based item position (null for the opening), cycle, visit, scheduled mark, decision time on the 48 kHz clock, outcome and any linked gesture revision. Local session exports include individual cue decisions. `started` and `stopped` link to the action revision. `manual_priority`, `idle`, `unsupported` and `unavailable` explain skipped requests. Inspect `presenter_gesture` for the first returned frame and final action state. A started action alone cannot prove visibility on a receiver.

## Local regression

Use Windows x64 with the project FFmpeg tools, packaged workers, and a local Mandarin voice. The [script tests](../apps/media-worker/tests/interop/script_gestures.rs) use synthetic shows and temporary recordings.

```powershell
cargo test --locked --workspace
cargo xtask package-portable
$env:FFMPEG_BIN = (Resolve-Path target/interop/tools/ffmpeg/ffmpeg-9.0.2-essentials_build/bin).Path
$env:ORANGE_TEST_PROGRAM_WORKER = (Resolve-Path target/portable-0.2.181/orange-media-worker.exe).Path
$env:ORANGE_TEST_MEDIA_WORKER = $env:ORANGE_TEST_PROGRAM_WORKER
$env:ORANGE_OUTPUT_TEST_HOME = (New-Item -ItemType Directory -Path (Join-Path $env:TEMP ([guid]::NewGuid()))).FullName
cargo test --locked --workspace --test interop -- gestures::script:: --ignored --test-threads=1 --nocapture
```

Compare the exported decisions with the decoded landscape and portrait RTMP feeds and MP4 recording. The opening-only case checks a GLB presenter that skips a blink and completes a greeting. Use the [team exercise](team-programme.md) with a disposable database to check transfer and permissions. Device, provider, endurance and native macOS checks remain separate.
