# Protect local inputs at startup

Use **开场输入保护** in the independent studio or a Windows local room with a scene selected. This is useful when the presenter needs to prepare a window or check a microphone after the programme starts.

For fixed parts of the final picture, configure [opening programme masks](opening-masks.md). The masks can be reused independently of the four input switches.

1. Before checking the broadcast, select one or more groups. **保护全部输入** selects all four. Clear individual boxes to leave those groups available.
2. Check the summary, then review the output and audio plan. In the independent studio, changing the choices invalidates an earlier check. A Windows room checks the actual request again on start.
3. Verify each applied [picture cover](capture-curtain.md) and [audio lock](input-mutes.md) in the live controls. Review and release one group at a time. Confirm that protected sources are healthy and the intended sends are enabled.
4. Check the choices again before each broadcast. A live release affects only that session. These settings stay in the current setup while it remains open. New setups default to all inputs available. Scene files, transfers and room profiles contain no opening choices.

| Selection | Effect from the start |
| --- | --- |
| 遮挡窗口和显示器 | Replace window and display layers with a neutral picture on every canvas. |
| 遮挡摄像头 | Replace camera layers independently of windows and displays. |
| 静音麦克风 | Exclude the programme microphone from the stream, recording and monitor. |
| 静音系统声 | Exclude system audio from the same three buses. |

Covers apply even to sources introduced by later takes and to separately rendered clean recordings. The mixer keeps the saved faders and sends. The running worker retains both types of protection during background operation and controller reattachment. History reports the applied programme sample for each change.

## Limits

Device acquisition, source health checks and editor previews can continue. Media, test tones, presenter speech and other layers can still reach the audience. Use full standby to cover the entire programme. Check external relay, test signal, presenter-only and supervised broadcasts separately. They do not use this setting.

## Local verification

Run `cargo test --locked --workspace -- opening_inputs` for config, routing, PCM and review tests. For the packaged tests, use the isolated profile and executable variables in [the capture cover guide](capture-curtain.md#reproduce-locally). Run each test separately with `--ignored --nocapture --test-threads=1` after the test name.

- `cargo test --locked -p orange-streaming --bin orange-streaming -- opening_inputs_start_at_zero` exercises the studio controls, recording and reattachment.
- `cargo test --locked -p orange-media-worker --test interop -- opening_inputs_cover_first_encoded_frames` uses a dedicated Windows test window and two local receivers. It checks decoded frames from the beginning of both streams and a clean MP4, including a delayed copy, a dissolve and a reviewed release.

These exercises use synthetic sources. Physical camera, microphone, system audio and public platform checks remain separate.
