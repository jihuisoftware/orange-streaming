# Orange Streaming

Rust 原生 Windows 虚拟角色直播工作室。0.1.4 可以直接用房间所选的 2D 或 GLB 3D 角色开播，把中文开场词、人工插播和本机模型的问答送往一至两个直播目的地。工作台也能转推外部已编码节目。麦克风输入、平台侧开播确认及完整版团队运营仍在开发中。

## 桌面排练

1. 安装 MSI，从开始菜单打开 Orange Streaming。编辑开场词后点击“播报开场词”。需在 Windows 中装有简体中文语音和可用的音频输出设备。
2. 在本机启动已有的 Ollama 服务并准备中文模型。点击“连接本机 Ollama”，选择模型，再输入问题并点击“发送并播报”。应用连接本机回环地址的 11434 端口，会列出本地模型；默认不访问远程推理服务。
3. 等角色说完后再追问，应用携带当前会话最近六个已完整播出的问答。点击“打断”取消正在生成或播报的回答，迟到事件会被丢弃。当前版本的会话记忆随窗口关闭而清空，房间草稿保存在磁盘。

## 角色资产

在“角色排练”中可选择小橘卡通鸭或赤栗 3D 狐狸。点击“打招呼”可观察挥翅或摆尾。选角会保存到房间，切换角色会取消旧回合。点击“导入角色包”，选择素材目录里的 `character.json`，工作台验证后将内容按哈希保存到当前用户素材库。修改已发布角色的文件需提升清单版本。原始素材目录之后可以移动。

两套内置素材及其绑定清单位于 [assets/characters](assets/characters)。2D 图层使用等尺寸透明 PNG，清单按顺序叠加，可根据开口范围、眨眼和招呼切换。3D 使用单个内嵌纹理与 BIN 的 GLB，支持三角形、基础颜色、纹理、不透明或 Alpha Mask 材质、四权重蒙皮和位置形态键。节点绑定以完整路径指向关节旋转（局部轴和角度）或 `morph_index`。在 `renderer.actions` 中可选填写 `idle` 和 `greet` 的动作名，支持位移、旋转和缩放的 STEP、LINEAR、CUBICSPLINE 片段。角色文件中的外部资源引用和需要额外解码器的扩展会在导入时提示。

美术制作时，可在 Blender 界面把纹理、蒙皮和动作一起导出为 glTF Binary，再填写清单映射。发布包自带的狐狸是由项目 Rust 资产工具生成的 GLB。编辑和渲染下面的样片无需启动 Blender：

```powershell
cargo xtask avatar check assets/characters/copper-fox
cargo xtask avatar render assets/characters/copper-fox 80 target/fox-preview.png
cargo run --release --locked -p xtask -- avatar bench assets/characters/copper-fox 600
```

独立渲染器 `orange-avatar-worker.exe` 从标准输入接收 JSON 会话描述及逐帧控制。每帧在标准输出返回 8 字节小端 48 kHz 时间戳，后接固定尺寸 RGBA8。桌面预览使用 640×360，当前离屏实现为 CPU 深度缓冲光栅化和 2D 图层缓存。720p 离屏测试与未来的编码、网络链路分别验收。

2026-12-02 的开发机基线中，2D 和 3D 样例各以 1280×720、25 fps 离屏运行 600 秒，各生成 15,000 帧，测试时钟记录的跳帧数均为零。2D 缓存命中占大多数，P95 为 2 微秒，最慢一帧 36.7 ms；3D 光栅化 P95 为 9.54 ms。该测量针对渲染内核，未包含 IPC、桌面合成或推流编码。另一次真实中文语音测试通过独立的渲染进程验证了两套资产在同一采样点张口并恢复中性姿态。

还用 Khronos 的 Fox 测试了内嵌纹理、蒙皮、独立关节绑定与动画片段。该外部样例仅用于开发机互操作验证。[Khronos Fox 样例及署名](https://github.com/KhronosGroup/glTF-Sample-Assets/tree/main/Models/Fox)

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
cargo build --locked -p orange-media-worker -p orange-avatar-worker
$env:ORANGE_TEST_MEDIA_WORKER = (Resolve-Path target\debug\orange-media-worker.exe).Path
$env:ORANGE_TEST_AVATAR_WORKER = (Resolve-Path target\debug\orange-avatar-worker.exe).Path
cargo test --locked -p orange-streaming -- --ignored --nocapture --test-threads=1
```

在工作台编辑房间名或开场词时，程序自动保存到当前用户的 `%LOCALAPPDATA%\Orange Streaming\studio.sqlite3`。点击“播放嘴型样本”可观察同一份回放的口型，点击“打断”立即回到待机。样本时钟为 48 kHz，内含一次取消和一次迟到的旧回合指令。

## Windows 测试安装包

构建机使用 WiX 4.0.6 和 .NET SDK。以下命令生成当前用户范围的测试 MSI：

```powershell
dotnet tool install --tool-path .\target\packaging-tools wix --version 4.0.6 --allow-roll-forward
cargo xtask package-windows
```

打包命令使用 Cargo 实际生成的三个二进制文件和工作区版本，输出 `target/installer/OrangeStreaming-<版本>-x64.msi` 及同名 SHA-256 校验文件。安装程序注册开始菜单入口，程序文件位于当前用户的 Programs 目录。项目数据库独立于安装目录，卸载程序保留房间草稿。

## 角色直播

1. 在“角色排练”选好角色，编辑开场词。打开“直播中控”，选择“当前角色”，填写获授权的目的地服务器和推流码，然后点击“开始角色直播”。至少一路开始发送后，后台会合成开场词并播出。
2. 中控显示实际节目编码前的缩略画面、节目时长及逐路状态。可输入插播词或打断当前回答；直播问答框可指定本机已有的 Ollama 模型。已完整送入节目编码的最近六轮问答供下一轮参考。模型、声音与推流都由后台任务执行，关闭工作台窗口后继续工作；重新打开中控可以查看并结束原场次。
3. 本机媒体进程按 48 kHz 音频采样时钟向独立的角色进程请求画面，编码 1280×720 / 25 fps H.264 Baseline 视频与 48 kHz 单声道 AAC，将同一组编码包发给各目的地。渲染器断开时停止当前语音、切换备用画面和静音，并尝试重启渲染器。中控缩略预览当前为静音，接收端获得带声音的节目。

编码通过 Rust 调用 Windows Media Foundation 同步 H.264 和 AAC 系统组件。系统需具备相应媒体功能，安装包携带自研工作进程，中文语音使用系统已安装的声音。测试时 FFmpeg 作为独立收流与解码工具。[微软 H.264 编码器说明](https://learn.microsoft.com/en-us/windows/win32/medfound/h-264-video-encoder) · [微软 AAC 编码器说明](https://learn.microsoft.com/en-us/windows/win32/medfound/aac-encoder)

## 外部节目转推

1. 在“直播中控”选择“外部节目”，填写一至两个目的地。服务器栏填平台的 RTMP/RTMPS 服务器和应用路径，推流码栏填该路的完整流名及平台附加参数。点击“启动接收与转推”。目标设置和接管凭据使用当前 Windows 用户的 DPAPI 保护后保存在本机。
2. 在同一台机器的 OBS 中选自定义服务器，复制工作台显示的输入地址和输入推流码，使用 H.264 视频与 AAC 音频开始推流。工作进程复用输入的编码包，并独立为每个目标连接、发送和重试。目标重连后从新的关键帧重新开始。
3. 工作台显示每路的连接阶段和本次连接发送的媒体字节。可以单独停推或恢复，也可关闭工作台窗口再重开接管。“停止本场转推”关闭本机媒体工作进程。观看端是否已经开播仍需平台侧核验。

本机 RTMP 入口默认使用 19350 端口，受令牌保护的控制端口为 19351，均只监听回环接口。按标准系统证书校验远端 RTMPS 证书。FFmpeg 仅用于开发测试，安装包内的媒体工作进程由 Rust 实现。

### 独立收流验证

给 `FFMPEG_BIN` 环境变量设置含 `ffmpeg.exe` 和 `ffprobe.exe` 的测试工具目录，然后执行：

```powershell
cargo test --locked -p orange-media-worker --test interop healthy_destination -- --ignored --nocapture
```

测试创建动态端口，实时发送 25 fps H.264 和 48 kHz AAC；中断一路接收端 60 秒，再恢复、单独停推和重新启用。它独立解码各次收流文件并与连续健康路的视频、音频包时间戳及内容哈希核对。日志与录像的位置在测试输出中显示。

2026-12-02 的 0.1.2 Windows 本机互操作测试使用 FFmpeg 9.0.2、320×180 测试图和 997 Hz 测试音。健康路共收到 1,780 个视频包与 3,358 个音频包，最大间隔分别为 40 ms 和 22 ms。另一路恢复监听后 0.99 秒内重新进入发送状态，恢复片段首个视频包为关键帧，两个轨道的包均能在健康路中匹配。此次使用本机 RTMP 端点，真实平台接收、RTMPS 端到端互通、720p 容量与长时间试播需分别验收。

### 原生角色双路验证

在安装了中文声音的 Windows 用户会话中，设置上述 `FFMPEG_BIN` 并运行以下测试。输入来自项目渲染进程和 Windows 中文语音，测试会在同一台机器上启动两个独立接收端。可将 `ORANGE_TEST_CHARACTER` 改为 `orange-duck`，也可通过 `ORANGE_TEST_NATIVE_MODEL` 指定已安装的本地 Ollama 模型，额外覆盖两轮直播问答。

```powershell
cargo build --locked --release -p orange-media-worker -p orange-avatar-worker
$env:ORANGE_TEST_PROGRAM_WORKER = (Resolve-Path target\release\orange-media-worker.exe).Path
$env:ORANGE_TEST_CHARACTER = 'copper-fox'
cargo test --locked -p orange-media-worker --test interop character_programme_reaches_two_receivers -- --ignored --nocapture
```

2026-12-02 的 0.1.4 狐狸测试使用本机 gemma4:26b。模型在第二轮回答中复述了第一轮代号，两个观看端解码出的两个回答时段均有语音。每路取得 863 个视频包、1,616 个音频包，首次明显开口与首段语音在同一 40 ms 视频帧窗口内。测试打断播报后检查尾部静音，并终止该场的渲染子进程，验证备用画面、重新启动与连续视频时间戳。该次短测用于验证链路可用性，长播耐久与真实平台仍单独验收。
