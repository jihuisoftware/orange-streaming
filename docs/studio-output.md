# 独立场景窗口的录制与推流

## 从本机录像开始

1. Windows 在工作台顶栏打开「独立场景制作」，再点击「录制与推流」。也可直接运行 `orange-streaming.exe --scene-studio --output`。Mac 开发包直接进入场景制作，仍需原生验收。
2. 第一次可选「全屏测试」场景。需要校准声音时勾选同步提示音。普通场景不需要角色、AI、OBS 或外部服务。若选用了虚拟形象，请先匹配场景引用的角色版本。
3. 选择分辨率、帧率和目标码率。选择录像目录后，设定画幅、MP4 或 FLV 及分段长度。默认按 30 分钟分段，预留 128 MiB，不自动删除旧段。没有推流目标时只写本地录像。
4. 在调音台核对推流和录制两列，停止试听和十秒试录，断开模拟测试音。确认是否需要麦克风与系统声音。连接的显示器和系统声音可能包含通知、其他软件或通话，请只选已获许可的来源。
5. 点击「检查本场设置」。预检会核对素材、角色、设备、录像目录和编码器，不连接推流平台。更改场景、设备、画面或输出设置后需要重新检查。通过后再点「确认开始本地录像」。启动时会对确认时的配置再次检查。
6. 「暂停录像」会结束当前段，点击「继续录像」后由关键帧另起新段。点击「结束本场」并确认，等待录像收尾后检查最近文件。独立窗口不接管原有房间的后台会话。

## 同时发送多个画幅

每次点击「添加推流目标」新增一个目的地，最多 16 个。分开填写 RTMP 或 RTMPS 服务器地址和推流码，各路可独立选择横屏或竖屏。窗口内的推流码不保存到草稿，也不随场景导出。关闭窗口后重新填写。

- 推流使用与本地录像相同的节目时钟。相同画幅共享视频编码，录像和推流的混音可分离。若同时启用两者，确认按钮会明确提示「确认开始录像与推流」。
- 在「录制与推流」中核对每路的发送状态、码率和重试次数。可停用某一路并重新连接。连接状态只反映媒体进程，需另在平台观看端核验。
- 「节目监看」提供当前节目的静音缩略图，可选本场已启用的画幅。它来自媒体进程，和未切入的场景草稿分开。切场、遮挡或切换方向后，先等待匹配的新画面。关闭输出面板会停止请求节目缩略图，录像和网络发送继续。显示的共享数量只统计预览与播出都能取得画面且实例相同的来源。
- 可以停止本地录像并继续推流，再对本场已启用的画幅选择目录另录 MP4。停止录制不结束其他目标。
- 预览中修改场景后，选择直接切换、交叉淡化、淡出到黑场或双向擦除，再点「切到预览」。独立窗口的非直接切换使用 600 毫秒。切入角色层时需要开场已预载相同形象。
- 急需遮挡时点击「紧急遮挡并静音」。确认来源和声音后点「退出静音备用…」并再次确认。大素材的切场准备不占用操作员的控制请求线程。
- 预览调整不会自动改动在播的场景和声音。「应用调音台参数」只调整原有音轨，不更换实体设备。换设备需重新开播。停止预览不等于停止播出，使用「断开播出音频输入」可解除本次输出的设备输入。
- 关闭独立窗口时会请求确认并结束其所有输出。若控制端异常断开，独立会话收到管道结束后会尝试停止并完成本地文件。强制终止媒体进程或断电仍可能留下未收尾的片段。原 Windows 直播房间仍允许退出后重新接入。

## 平台和数据

独立窗口使用 `SceneStudio` 目录内的素材与播出记录。原房间和独立窗口的历史分开存储。它们在相同本机用户目录使用共同的推流目标锁，防止同时发送相同服务器和推流码组合。锁按目标摘要命名，进程退出后释放。两台物理机器仍需独立验证排他和接管。

Windows 使用 Media Foundation 编码。Mac 开发路径采用 [VideoToolbox 压缩会话](https://developer.apple.com/documentation/videotoolbox/vtcompressionsession-api-collection) 生成 H.264，用 AudioToolbox 做 AAC 编码。预编码一帧生成参数集，丢弃预热帧，正式首帧重新要求关键帧。两端复用 RTMP 发布、MP4 与 FLV 封装、场景合成与混音。Mac 的编码器支持、持续帧率、实际码率、音频起始延迟和语音合成均须原生验证。跨进程共享已接入 Mac Unix 套接字，设备权限、共享采集及断开重连仍需 Mac 实机检查。

## 受控复验

自动测试只用内置色条、测试音、示例文件及内置小橘形象。测试程序在子进程中设置独立数据目录，双路测试只建立 127.0.0.1 接收器。以下 Windows 示例要求已准备 FFmpeg 和 FFprobe。

```powershell
cargo build --locked --release -p orange-media-worker -p orange-avatar-worker
$env:ORANGE_OUTPUT_TEST_HOME = (New-Item -ItemType Directory -Path ("target/interop/studio-" + [guid]::NewGuid().ToString("N"))).FullName
$env:ORANGE_TEST_MEDIA_WORKER = (Resolve-Path target/release/orange-media-worker.exe).Path
$env:FFMPEG_BIN = (Resolve-Path target/interop/tools/ffmpeg/ffmpeg-9.0.2-essentials_build/bin).Path
cargo test --locked -p orange-streaming --bin orange-streaming production::tests::independent_ -- --ignored --nocapture --test-threads=1
node tools/test-support/studio-output-report.mjs $env:ORANGE_OUTPUT_TEST_HOME
node tools/test-support/monitor-report.mjs $env:ORANGE_OUTPUT_TEST_HOME
```

输出测试目录内的 `output.html` 包含 9 份录像和收流回放。脚本逐包检查视频时间、独立解码音视频，再核对备用段的遮挡、恢复、静音和淡化。FLV 仅为网页播放作重封装，`verified.json` 记录原文件摘要。浏览器定位不作为逐帧测量依据。

`monitor.html` 按同一个节目采样点并排显示编码前缩略图和收流解码帧。报告脚本用 48 kHz 节目时间与实际帧率确定帧序号，计算同尺寸 RGB 平均绝对差。该数值用于发现取错画面，不代表网络延迟或平台画质。可给 `monitor-report.mjs` 追加第二个参数，指向保存同版本、同平台 `final-1.json` 等自检记录的目录。

Mac 上执行 [原生构建](scene-studio.md) 时默认运行本地编码器、录像、控制端断开和角色素材测试。需要双路回环时，先将 `FFMPEG_BIN` 设为包含 ffmpeg 和 ffprobe 的本机绝对目录，并设置 `ORANGE_TEST_STUDIO_LOOPBACK=1`。在构建输出的 `output` 目录运行同一报告脚本。请区分 Windows 测试、跨目标编译和 Mac 原生证据。
