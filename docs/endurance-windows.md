# Windows 双路四小时本机基线

2026-12-20，北京时间。使用单独保存的 Orange Streaming 0.2.17 媒体程序和测试程序，固定 720p、25 fps。一个本机房间生成测试色条与 1 kHz 同步提示音，横竖两路通过 RTMP 分别发给两个独立的 FFmpeg 监听进程。发送于 02:06:59 开始，06:07:11 结束，随后逐包和逐帧检查两份原始 FLV。

**已通过本机回环基线。** 这次没有使用平台账号、摄像头、麦克风、模型或其他物理节点。0.2.22 的短播有单独目录。正式发布仍须验证两个真实授权平台的 4 小时试播，以及两个团队、两台独立主机、四路输出的 24 小时运行。

## 环境和版本

- Windows x64，26H2，系统构建 26300.10251。CPU 为 Intel Core Ultra 5 135H。FFmpeg 与 FFprobe 为 9.0.2 essentials。
- 测试程序 `interop.exe` 的 SHA-256 为 `3291c474993628335bbc0860e2d6aacf0a59d2e461aaba75b385af7d0d8f1213`。
- `orange-media-worker.exe` 的 SHA-256 为 `b1392d7db7f7b6c5a3bec26e5dc8fcda31595776a3bb1dc1391bb629834e115a`。两份程序在测试前后哈希相同。
- 原始目录为 `target/interop/soak-0217-3429de54249f4a8baebd66685aaa8b4e/sync-soak-13828-1797703619144`，程序副本在其父目录。保留原始文件供复验。

## 结果

| 观测项 | 横屏 | 竖屏 |
|---|---:|---:|
| H.264 画面 | 1280 × 720 | 720 × 1280 |
| 解码视频帧 | 360,196 | 360,196 |
| AAC 包，48 kHz 单声道 | 675,365 | 675,365 |
| 配对事件 | 14,407 | 14,407 |
| 绝对偏差 P95 | 0 ms | 0 ms |
| 首尾事件偏差变化 | 0 ms | 0 ms |
| 发送重试、跳帧、积压丢包 | 0 / 0 / 0 | 0 / 0 / 0 |
| 队列峰值 | 5 | 5 |
| 视频时长 | 14,407.840 秒 | 14,407.840 秒 |
| 原文件字节数 | 490,372,643 | 499,226,541 |

观测经过 14,412.168 秒，与视频时长相差 4.328 秒，包含启动、采样边界和节目运行速度的影响。音画偏差来自已解码的闪光和提示音事件，不代表端到端观看延迟。检测器排除无法覆盖完整匹配窗口的边界事件，首个有效配对在第 1 秒，最后一个在第 14,407 秒。两条音轨的最后一个包均从 14,407.765 秒开始，标记时长 21 毫秒，尾端比视频结束早约 54 毫秒。未观察到持续漂移。

### 性能

- 共记录 2,882 次资源采样，其中 2,881 次同时有两路和节目帧率。8 个瞬时节目帧率读数低于 24 fps，最低 19.36 fps，出现在同时编译其他版本的时段。未做受控对照，不能确定因果关系。没有出现诊断观测丢失。报告可以跳到对应时刻核对。
- 媒体进程工作集峰值为 152.55 MiB。首分钟后第一次采样为 157,601,792 字节，最后一次为 158,560,256 字节，增加 958,464 字节。首分钟后前 15 分钟平均 150.83 MiB，最后 15 分钟平均 151.23 MiB。平均单核等效 CPU 为 43.15%。未测 GPU 显存和整机负载。

### 停止告警

两路接收器的 `out0.log` 和 `out1.log` 在停止时各有一条 `Error during demuxing: I/O error`。本次控制端正常下播，整个文件的音视频包时钟检查和 FFmpeg 严格解码均通过。另在回环端口使用 FFmpeg 自行推送 5 秒校准片给相同的 FFmpeg 监听器，发送结束时复现相同提示，发送、接收和独立文件解码的退出码均为 0。该对照保存在 `target/interop/native-media-0222-1797716633730/control-ffmpeg`。这只能说明同样的提示也会出现在其他发送程序断开时，不能据此忽略运行期间的 I/O 错误。平台侧结束状态仍需独立确认。

## 核查或重新演练

在 Orange Streaming 根目录用 Node.js 复查既有证据。原测试进程必须已经成功退出。核查脚本不替代解码测试。

```powershell
$run = 'target/interop/soak-0217-3429de54249f4a8baebd66685aaa8b4e/sync-soak-13828-1797703619144'
node tools/test-support/soak-audit.mjs $run
node tools/test-support/quality-report.mjs $run
```

`audit.json` 记录程序版本、采样、事件与文件摘要。`report.html` 提供发送端时间选择和收流端逐分钟表。`out0.sync.json` 与 `out1.sync.json` 保存各事件时间和偏差。用 `diagnostics.jsonl` 核对发送次数、停止原因和重试。原始 FLV 的 SHA-256 如下。

- 横屏为 `aab1f30692f91cf136b05888b1e18063840c3eea2fa076e4451be91d2cc75da3`。
- 竖屏为 `33804e537a694086ead49c49c68a5b8bbae7dd2aacb0826a9d2048c8d2d8e7b0`。

如需在当前源码版本重新演练，使用新的证据目录和稳定的媒体程序副本。先准备包含 FFmpeg、FFprobe 的目录和至少 3 GiB 可用空间。长时间测试期间避免覆盖程序文件。

```powershell
cargo build --locked --release -p orange-media-worker
$folder = (New-Item -ItemType Directory -Path ("target/interop/soak-" + [guid]::NewGuid().ToString("N"))).FullName
Copy-Item -LiteralPath target/release/orange-media-worker.exe -Destination $folder
$env:ORANGE_TEST_PROGRAM_WORKER = Join-Path $folder 'orange-media-worker.exe'
$env:ORANGE_TEST_NATIVE_EVIDENCE = $folder
$env:FFMPEG_BIN = (Resolve-Path target/interop/tools/ffmpeg/ffmpeg-9.0.2-essentials_build/bin).Path
$env:ORANGE_LOCAL_SOAK_SECONDS = '14400'
cargo test --locked --workspace --test interop -- endurance::controlled_dual_output_soak --ignored --exact --nocapture --test-threads=1
```

[测试实现](../apps/media-worker/tests/interop/endurance.rs) · [发布验收标准](roadmap.md) · [阶段记录](progress.md)
