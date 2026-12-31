# Schedule a scene with a mixer memory

A single automatic scene change can recall an approved sound setup. For example, a presenter can finish a demonstration and move to a clip with the microphone removed from the public mix. Use the independent studio or a Windows local scene room with a matching worker.

## Set up the change

1. Start a recording rehearsal. In **本场混音记忆**, store the desired applied mix in A or B. Restore the mix for the present scene. Only a slot that differs from the live mix is offered.
2. Prepare the next scene and select **预载预览素材**. Select the trigger and transition. The usual triggers are available, including a relative delay, a local time, the end of a media layer or slideshow, and a visible scene countdown.
3. Choose **安排并调用混音 A…** or the corresponding B button. Review the target scene, trigger, effect, faders, processing and all three send matrices. A changed route can make private audio public. Optionally select a [fader duration](mix-memories.md#fade-between-two-mixes) or match it to the transition. Choose **返回预览** or Escape to cancel the review.
4. Select **确认自动切场并调用 A** for A. Check that the active schedule shows **联动混音 A**. Arming activates any required capture devices and leaves the current output mix in place. The media worker owns the confirmed schedule, including while the desktop is disconnected.
5. At the trigger, check the first frame time and applied mixer time. For a dissolve, the new sends and processing apply to both sides from the first frame. A requested fader change starts at that sample, including during an early take. The final scene version appears after the transition. The master mute and input locks remain in force. Use a short playback check to verify what the audience will hear.

## Change or cancel a schedule

- **暂停切场倒计时**, resume, extend and restart adjust the relative countdown without changing the approved mix. **立即切入已安排场景** requests both changes at the next eligible frame. **取消自动切场** cancels both.
- The worker checks the session, standby generation, audio inputs, applied mixer version, memory revision and locks. Editing either memory, changing a send or engaging an input lock while waiting invalidates the combined action. The check also runs during a paused countdown. Use the safety controls when needed and review the next take again.
- A lost source, an expired wall-clock trigger, entry into standby or an invalid mix leaves the existing scene in place. Standby can still cover the programme. Inspect the reason before scheduling a replacement.
- Use **安排切场…** for a scene change with no mixer recall. Individual scene files, room transfers and playlist entries contain no session mix memory.

## Verification

The local history and redacted export record the chosen slot with each scheduling event. A cancelled schedule has no recall receipt. Compare the triggered programme sample with the applied mix sample and the first frame of the incoming visit. These times describe the local programme clock. Receivers can buffer audio and video.

Run `cargo test --workspace --locked -- automatic_mix` for review and worker tests. For packaged trials use the disposable profile, FFmpeg and matching worker described in [mix memories](mix-memories.md#reproduce).

```sh
cargo test --workspace --locked --bin orange-streaming -- --ignored --nocapture --test-threads=1 automatic_mix
```

The studio trial decodes both loopback streams and a recording at 25 and 30 fps. It compares picture changes with raw monitor samples and separate audio routes. A separate clip trial checks both trim points, pause, resume and recall at the first eligible frame after playback ends. The room trial checks cancellation after a mixer edit, an early take and master mute.
