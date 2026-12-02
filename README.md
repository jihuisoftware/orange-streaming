# Orange Streaming

Rust 原生 Windows 虚拟角色直播工作室。0.1.2 支持本地角色排练及外部节目的双目的地转推。Windows 中文语音可离线播报，本机 Ollama 可进行文字问答。角色嘴型取自合成音频。当前推流入口接受外部已编码节目，原生角色的编码输出与麦克风输入仍在开发中。

## 桌面排练

1. 安装 MSI，从开始菜单打开 Orange Streaming。编辑开场词后点击“播报开场词”。需在 Windows 中装有简体中文语音和可用的音频输出设备。
2. 在本机启动已有的 Ollama 服务并准备中文模型。点击“连接本机 Ollama”，选择模型，再输入问题并点击“发送并播报”。应用连接本机回环地址的 11434 端口，会列出本地模型；默认不访问远程推理服务。
3. 等角色说完后再追问，应用携带当前会话最近六个已完整播出的问答。点击“打断”取消正在生成或播报的回答，迟到事件会被丢弃。当前版本的会话记忆随窗口关闭而清空，房间草稿保存在磁盘。

## 本地构建

从源码使用完整工作台时，先运行 `cargo build --workspace --locked`，将媒体工作进程与桌面程序生成在同一目录。

在 Windows x64、Rust stable MSVC、Visual Studio C++ Build Tools 和 Windows SDK 环境，从仓库根目录执行：

```powershell
cargo test --workspace --locked
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo xtask replay fixtures/rehearsal.json
cargo run --locked -p orange-streaming
```

在运行着本地模型、装有中文语音和音频输出设备的 Windows 会话中，可单独执行真实后端测试。播放器测试使用静音监听，仍通过真实的系统音频时钟驱动角色：

```powershell
cargo build --locked -p orange-media-worker
$env:ORANGE_TEST_MEDIA_WORKER = (Resolve-Path target\debug\orange-media-worker.exe).Path
cargo test --locked -p orange-streaming -- --ignored --nocapture --test-threads=1
```

在工作台编辑房间名或开场词时，程序自动保存到当前用户的 `%LOCALAPPDATA%\Orange Streaming\studio.sqlite3`。点击“播放嘴型样本”可观察同一份回放的口型，点击“打断”立即回到待机。样本时钟为 48 kHz，内含一次取消和一次迟到的旧回合指令。

## Windows 测试安装包

构建机使用 WiX 4.0.6 和 .NET SDK。以下命令生成当前用户范围的测试 MSI：

```powershell
dotnet tool install --tool-path .\target\packaging-tools wix --version 4.0.6 --allow-roll-forward
cargo build --locked --release -p orange-streaming -p orange-media-worker
.\target\packaging-tools\wix.exe build packaging\windows\product.wxs -arch x64 -d ProductVersion=0.1.2 -d DesktopExe=target\release\orange-streaming.exe -d MediaWorkerExe=target\release\orange-media-worker.exe -o target\installer\OrangeStreaming-0.1.2-x64.msi
```

安装程序注册开始菜单入口，程序文件位于当前用户的 Programs 目录。项目数据库独立于安装目录，卸载程序保留房间草稿。

## 外部节目转推

1. 在“外部推流”中填写一至两个目的地。服务器栏填平台的 RTMP/RTMPS 服务器和应用路径，推流码栏填该路的完整流名及平台附加参数。点击“启动接收与转推”。目标设置和接管凭据使用当前 Windows 用户的 DPAPI 保护后保存在本机。
2. 在同一台机器的 OBS 中选自定义服务器，复制工作台显示的输入地址和输入推流码，使用 H.264 视频与 AAC 音频开始推流。工作进程复用输入的编码包，并独立为每个目标连接、发送和重试。目标重连后从新的关键帧重新开始。
3. 工作台显示每路的连接阶段和本次连接发送的媒体字节。可以单独停推或恢复，也可关闭工作台窗口再重开接管。“停止本场转推”关闭本机媒体工作进程。观看端是否已经开播仍需平台侧核验。

本机 RTMP 入口默认使用 19350 端口，受令牌保护的控制端口为 19351，均只监听回环接口。按标准系统证书校验远端 RTMPS 证书。FFmpeg 仅用于开发测试，安装包内的媒体工作进程由 Rust 实现。

### 独立收流验证

给 `FFMPEG_BIN` 环境变量设置含 `ffmpeg.exe` 和 `ffprobe.exe` 的测试工具目录，然后执行：

```powershell
cargo test --locked -p orange-media-worker --test interop -- --ignored --nocapture
```

测试创建动态端口，实时发送 25 fps H.264 和 48 kHz AAC；中断一路接收端 60 秒，再恢复、单独停推和重新启用。它独立解码各次收流文件并与连续健康路的视频、音频包时间戳及内容哈希核对。日志与录像的位置在测试输出中显示。

2026-12-02 的 0.1.2 Windows 本机互操作测试使用 FFmpeg 9.0.2、320×180 测试图和 997 Hz 测试音。健康路共收到 1,780 个视频包与 3,358 个音频包，最大间隔分别为 40 ms 和 22 ms。另一路恢复监听后 0.99 秒内重新进入发送状态，恢复片段首个视频包为关键帧，两个轨道的包均能在健康路中匹配。此次使用本机 RTMP 端点，真实平台接收、RTMPS 端到端互通、720p 容量与长时间试播需分别验收。
