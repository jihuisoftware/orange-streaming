# Orange Streaming

Rust 原生 Windows 虚拟角色直播工作室。当前工程提供节目时间线回放、2D 角色无声动作预演，以及本机 SQLite 房间草稿。真实语音对话、对外推流和完整发行验收仍在开发中。

## 本地构建

在 Windows x64、Rust stable MSVC、Visual Studio C++ Build Tools 和 Windows SDK 环境，从仓库根目录执行：

```powershell
cargo test --workspace --locked
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo xtask replay fixtures/rehearsal.json
cargo run --locked -p orange-streaming
```

在工作台编辑房间名或开场词时，程序自动保存到当前用户的 `%LOCALAPPDATA%\Orange Streaming\studio.sqlite3`。点击“播放嘴型样本”可观察同一份回放的口型，点击“打断”立即回到待机。样本时钟为 48 kHz，内含一次取消和一次迟到的旧回合指令。

## Windows 测试安装包

构建机使用 WiX 4.0.6 和 .NET SDK。以下命令生成当前用户范围的测试 MSI：

```powershell
dotnet tool install --tool-path .\target\packaging-tools wix --version 4.0.6 --allow-roll-forward
cargo build --locked --release -p orange-streaming
.\target\packaging-tools\wix.exe build packaging\windows\product.wxs -arch x64 -d ProductVersion=0.1.0 -d DesktopExe=target\release\orange-streaming.exe -o target\installer\OrangeStreaming-0.1.0-x64.msi
```

安装程序注册开始菜单入口，程序文件位于当前用户的 Programs 目录。项目数据库独立于安装目录，卸载程序保留房间草稿。
