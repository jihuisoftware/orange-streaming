# Two mixes for one live show

Use **本场混音记忆** in the independent studio or a local Windows room to switch between two sound setups without stopping the programme. Use a matching desktop and media worker. Start with a recording-only rehearsal.

## Try a music bed and a quieter demonstration

1. Apply the opening mix and wait for it to take effect. Expand **本场混音记忆** and choose **保存到混音 A**. The worker copies the applied levels. Unsubmitted desk edits are excluded.
2. Lower the programme fader and choose which channels go to the stream, recording and monitor. Apply those settings, check the sound and choose **保存到混音 B**.
3. Choose **调用 A…**. Review each send and fader. Changed entries show the old and new values. Check processing changes too. **确认调用 A** sends the request. **放弃本次操作** leaves the mix alone.
4. Wait for **混音 A · 当前**. Use B to return to the quieter mix. Choose **覆盖** to replace a memory with the applied mix or **清除** to empty it. Both require confirmation and leave the programme unchanged.

Recalling a mix can restore a channel that was muted or routed away from the audience. Review the sends even while master mute or an [input lock](sound-desk.md) is active. Those protections stay in place and the recalled mix will be audible when you remove them. Existing media fades, per-layer sends and local playback volume remain independent.

To recall A or B when a new scene starts, [link the memory to a preloaded take](scene-mix-take.md). The review includes the target scene and the routing changes.

## Scope and timing

- Each memory contains four channel faders and their mutes, all three output send matrices, ducking, compressor settings, noise reduction, limiting and timing offsets. The master mute, input locks, devices and scene layers are excluded. Recall updates the live mix and leaves the preview draft alone.
- A single worker owns both slots for one session. Closing the desk while the programme runs in the background preserves both. Ending the session discards them. An audio input change or reconnect invalidates the saved slots. Wait for stable audio before storing them again.
- Standby, a pending mixer or input change, a protected voice question and a timed microphone release prevent edits. A stale confirmation cannot replace a newer mix or memory revision. Check the current state after another operator changes the mixer.
- A recall increments the mix version. The next eligible 48 kHz block uses the new settings across all buses. An in-flight block finishes under its old settings. The history entry records command acceptance at the last completed block. Use the applied sample to measure a change in actual output. Exported memory receipts contain the slot, action, revisions and programme time.

## Reproduce

Run `cargo test --workspace --locked -- mixer::memory::` for the worker tests. For packaged trials set `ORANGE_TEST_MEDIA_WORKER` to the worker executable, `FFMPEG_BIN` to a directory with FFmpeg and FFprobe, and `ORANGE_OUTPUT_TEST_HOME` to a new absolute directory. In a disposable Windows shell point `LOCALAPPDATA` at that same directory.

```sh
cargo test --workspace --locked --bin orange-streaming -- --ignored --nocapture --test-threads=1 session_mix_memories_restore_three_buses_after_handoff room_memories_keep_master_mute_and_reject_stale_recalls
```

The independent studio uses a generated tone, landscape and portrait RTMP loopback receivers, MP4 and a software listener at 25 and 30 fps. The Windows room uses a local recording. Neither test requires a platform account or audio hardware.
