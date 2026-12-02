# Orange Streaming

Rust 原生 Windows 虚拟角色直播工作室。0.1.1 排练构建支持在桌面编辑房间和开场词、使用 Windows 中文语音离线播报，并通过本机 Ollama 进行文字提问和追问。角色的嘴型取自合成音频，播放进度由系统播放器提供。语音输入和对外直播仍在开发中。

## 桌面排练

1. 安装 MSI，从开始菜单打开 Orange Streaming。编辑开场词后点击“播报开场词”。需在 Windows 中装有简体中文语音和可用的音频输出设备。
2. 在本机启动已有的 Ollama 服务并准备中文模型。点击“连接本机 Ollama”，选择模型，再输入问题并点击“发送并播报”。应用连接本机回环地址的 11434 端口，会列出本地模型；默认不访问远程推理服务。
3. 等角色说完后再追问，应用携带当前会话最近六个已完整播出的问答。点击“打断”取消正在生成或播报的回答，迟到事件会被丢弃。当前版本的会话记忆随窗口关闭而清空，房间草稿保存在磁盘。

## 本地构建

在 Windows x64、Rust stable MSVC、Visual Studio C++ Build Tools 和 Windows SDK 环境，从仓库根目录执行：

```powershell
cargo test --workspace --locked
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo xtask replay fixtures/rehearsal.json
cargo run --locked -p orange-streaming
```

在运行着本地模型、装有中文语音和音频输出设备的 Windows 会话中，可单独执行真实后端测试。播放器测试使用静音监听，仍通过真实的系统音频时钟驱动角色：

```powershell
cargo test --locked -p orange-streaming -- --ignored --nocapture --test-threads=1
```

在工作台编辑房间名或开场词时，程序自动保存到当前用户的 `%LOCALAPPDATA%\Orange Streaming\studio.sqlite3`。点击“播放嘴型样本”可观察同一份回放的口型，点击“打断”立即回到待机。样本时钟为 48 kHz，内含一次取消和一次迟到的旧回合指令。

## Windows 测试安装包

构建机使用 WiX 4.0.6 和 .NET SDK。以下命令生成当前用户范围的测试 MSI：

```powershell
dotnet tool install --tool-path .\target\packaging-tools wix --version 4.0.6 --allow-roll-forward
cargo build --locked --release -p orange-streaming
.\target\packaging-tools\wix.exe build packaging\windows\product.wxs -arch x64 -d ProductVersion=0.1.1 -d DesktopExe=target\release\orange-streaming.exe -o target\installer\OrangeStreaming-0.1.1-x64.msi
```

安装程序注册开始菜单入口，程序文件位于当前用户的 Programs 目录。项目数据库独立于安装目录，卸载程序保留房间草稿。
