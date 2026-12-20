# 独立场景制作与跨电脑移交

## 打开编辑器

Windows 在工作台顶栏点击「独立场景制作」，或运行 `orange-streaming.exe --scene-studio`。macOS 开发版直接进入场景制作。两端共用编辑器、场景包、图片与媒体校验、文字合成、预览和角色渲染协议。这个窗口使用独立的历史目录，不读取既有房间的凭据和排期。只有在「录制与推流」中检查并确认设置后才开始输出。[独立输出与收尾](studio-output.md)

独立窗口在 Windows 上优先使用 Direct3D 12，在 Mac 上配置 Metal。运行 `orange-streaming.exe --scene-studio --opengl` 可在 Windows 使用备用显示方式。部分系统无法通过窗口采集读取 OpenGL 画面。原有 Windows 直播中控仍使用原显示路径，不改变推流或录像的编码方式。

首次打开可看到两份测试信号草稿。选择「导入场景包」追加一个场景，或新建场景后添加图层。在「横屏 16:9」和「竖屏 9:16」分别设置位置、裁剪、可见状态与效果。选中图层可直接拖动。独立窗口可选择小橘、赤栗、榛果、Seed-san 或本地角色包目录。版本不匹配时必须明确选择替换，原图层保留至确认更换。

- Windows 草稿目录是 `%LOCALAPPDATA%\Orange Streaming\SceneStudio`。macOS 使用 `~/Library/Application Support/Orange Streaming/SceneStudio`。
- 每个目录只允许一个编辑窗口写入。自动保存先验证场景，再写入同目录临时文件并替换 `draft.json`。需要备份时先关闭编辑窗口，复制整个目录，包括 `scene-images`。草稿损坏时不会自动重置。
- 缺少采集绑定、角色或媒体预览时，选择「导出场景模板」。所有引用的原始图片和音视频仍要通过内容校验，隐藏图层也会打包。保存到新文件名，不覆盖原包。包内保留角色摘要，另行移交有权分发的角色包。
- 导入后，设备位置显示占位。没有授权时不会自动采集其他来源。请在播出电脑重新选择摄像头、显示器、窗口和角色，核对音轨、字体、素材播放和两个画幅，再用直播中控开播。导入独立草稿不改变正在播出的场景。

## 本机多房间

从顶栏「房间管理」新建房间或重命名当前房间。新房间从默认场景开始。默认仍打开 1 号房间。指定已有房间时使用 `--scene-studio --studio-room 2`，将数字改为列表中的房间编号。目录中的显示名称不会成为文件路径。

- 本窗口空闲时可确认切换。未保存的节目单、试录、文件处理或正在播出会阻止切换。目标房间已被占用或者草稿损坏时，保留原房间。
- 使用「新窗口打开」可以并行输出。每个房间有独立的草稿锁、媒体进程、会话、采集授权与控制凭据。房间列表按场次记录刷新时长和发送状态。状态滞后时请在对应窗口与观看端核对。「场次与录像」按当前编号查询。两个窗口共享同一台电脑的编码、设备和磁盘资源，实际容量需在目标机测量。
- 1 号房间继续使用 `SceneStudio` 根目录的 `draft.json` 和 `presenter.json`。新房间使用 `rooms/<编号>/`。同一操作系统用户的房间共享内容寻址素材库和场次数据库。目录清单 `rooms.json` 在首次新建或更名时生成。使用「保存本房间视频规格」写入本房间的 `video.json`，不会保存平台密钥。备份时先退出所有窗口。
- 这些是单用户的本机房间，与原 Windows 房间和团队服务分开，不提供跨用户访问控制。

### 两个房间与四路回环复验

准备发布程序和 FFmpeg。测试目录必须为空。测试使用两份独立工作台配置和两个媒体进程，分别输出横竖屏并录制。第一间播测试图和提示音，第二间从共享素材库读取绿色图片并保持静音。遮挡并结束第一间后，核对第二间继续输出，检查四份网络收流和两份 MP4，验证两间历史不能交叉读取。

```powershell
$env:ORANGE_OUTPUT_TEST_HOME = (New-Item -ItemType Directory -Path ("target/interop/rooms-" + [guid]::NewGuid().ToString("N"))).FullName
$env:ORANGE_TEST_MEDIA_WORKER = (Resolve-Path target/release/orange-media-worker.exe).Path
$env:FFMPEG_BIN = (Resolve-Path target/interop/tools/ffmpeg/ffmpeg-9.0.2-essentials_build/bin).Path
cargo test --workspace --locked --bin orange-streaming studio_rooms_keep_outputs_and_history_separate -- --ignored --nocapture
```

Mac 本机构建选择回环复验时另建独立的 `rooms` 目录。结果文件为 `rooms-verified.json`。同机双房测试不能替代两台独立节点的团队耐久验收。

## 在独立工作台使用团队房间

1. 点击顶栏「团队工作台」，填写 HTTPS 服务根地址和成员口令。本机测试服务可使用回环 IP 和端口。连接后按成员权限管理房间、场景与角色版本、排期、审批、节点和用量。团队推流在已配置的执行端进行，本机录制与推流仍需单独确认。
2. 有编辑权限时，可把当前本机房间作为团队草稿。提交包括房间名称、开场词、节目单、商品与知识资料、主持设定。团队场景包和当前选中的角色需分别发布。设备绑定和推流地址不随草稿上传。
3. 打开团队房间，选择取回角色和草稿或创建排练副本，核对内容并填写新房间名。若团队房间已选主场景，可同时取回场景和素材。下载按版本校验。取消或校验失败不会添加新房间，已验证并入库的共享素材可能保留。
4. 关闭团队窗口，打开「房间管理」并切换到新副本。主场景为首个场景，备用画面作为第二个场景保存，需要在本机输出设置中明确指定。若未取回场景则使用测试画面。团队角色未出现在主场景时，副本会另建角色排练场景。
5. 在含角色的场景中点「匹配场景角色」，按内容版本查找内置角色或已安装的角色包。也可以手动选择同一版本的目录。核对本机音色、画幅、媒体、采集权限和设备绑定后，再决定是否启用主持和输出。

关闭团队窗口会断开本次面板连接。已创建的本机副本独立保存，不随团队撤权自动删除，也不会同步后续变更。请在获准保存内容的设备上操作。

## 预览视频和试听

点击「+ 视频 / 音乐」选择 MP4、WAV、MP3 或 M4A。使用「暂停」「继续」「从头播放」控制草稿。隐藏视频画面不影响素材声音。独立编辑器默认关闭试听，勾选「送入监听」后可点击「试听素材」。表头显示是否已开启，电平条显示送入监听的素材混音峰值。试听音量不会修改素材的推流或录像音量。换场景、增减素材或更换文件后需重新开启。系统声音可能被同时直播的应用收录，建议先下播再用耳机检查。

在编辑器底部展开「检测 MP4 音画同步」，选择使用本软件色条和测试音录制的文件，可快检前 120 秒或逐帧检测最多 24 小时。参见[媒体测试和校准片](native-media.md)。

## 检查并选择采集来源

「窗口采集自检」会单独打开测试色条，在放大前后分别检查运动。添加采集图层后点击「选择窗口」「选择显示器」或「选择摄像头」，再选中实际来源。选择过程中可取消。解除所有预览绑定后，撤销不会重新打开设备。[操作、授权和实机验收](native-capture.md)

独立编辑器的「调音台」可以连接麦克风与系统声音，预演三路混音，试录并保存 WAV。若使用「解除全部预览绑定」，请留意它只影响画面来源。音频输入及试听需使用「断开预览音频」。[声音设置、回声防护和试录](sound-desk.md)

Mac 开发包暂以 macOS 14.0 为最低构建目标。独立工作台、媒体进程和角色进程均有 Mac 构建路径，已接入媒体输入、H.264、AAC、录像、RTMP 输出和[本机外部接流](studio-output.md#外部-rtmp-接流)。两端共用独立工作台的本机多房间管理。已接入[本机按键语音提问](studio-output.md#中文语音提问)的权限和离线识别路径。两端共用团队工作台，旧 Windows 房间数据迁移仍需补齐。Mac 端启动、权限、编码、实际画面与声音仍需原生验证。

## Windows 与 Mac 往返复验

在相同版本的源码根目录操作。测试用临时素材库，输出目录必须不存在。另需正常显示中文的系统字体。演练不会采集真实设备。模板包含两张图片、一个隐藏视频、色块、三层文字、一个逻辑摄像头和小橘透明形象。摄像头带延迟和中断保护，测试给它设置临时虚拟标识，再检查草稿和包内都没有该标识。

### 1. Windows 生成

```powershell
cargo build --release --locked -p orange-avatar-worker
$dest = (New-Item -ItemType Directory -Path ("target/exchange-" + [guid]::NewGuid().ToString("N"))).FullName
$env:ORANGE_EXCHANGE_WORKER = (Resolve-Path target/release/orange-avatar-worker.exe).Path
$env:ORANGE_EXCHANGE_OUT = Join-Path $dest send
$env:ORANGE_EXCHANGE_STAGE = 'send'
cargo test --locked -p orange-streaming --bin orange-streaming scene_studio::tests::native_scene_exchange -- --exact --ignored --nocapture
```

保留 `send` 目录的 `result.json`、横竖屏 PNG 和 `studio.orange-scene`。把文件复制到授权的 Mac，核对 SHA-256。

### 2. Mac 原生构建与编辑

安装原生 Rust 工具链和 Xcode 命令行开发工具。在 Mac 源码根目录用收到的文件绝对路径运行下列脚本。脚本仅构建本机架构，先跑共享模块测试，再将编辑器、媒体进程与角色进程放在同一个应用包内，检查架构并作本机临时签名。产物保存在 `target/installer/mac-*`，未做 Developer ID 签名或公证。省略参数时只生成本机起始样例。

```sh
sh packaging/macos/build.sh "$HOME/Downloads/studio.orange-scene"
```

带参数时，自动演练核对输入清单和素材，修改中文字幕、竖屏摄像头裁剪与横屏角色位置，保存后重新打开，再从应用包内启动角色进程生成四种内置角色的横竖屏预览，另核对 Seed-san 的署名已经绘制。只有小橘版本写入交换包，其他角色在独立预览副本上测试。把 `exchange` 子目录整体带回 Windows。另在 Mac 手动双击应用，导入起始包，选中「小橘 · 2D」，分别切换画幅、拖动图层、重新启动并检查本机草稿，再导出另一份包核对。手工结果与自动演练分别保存。

### 3. Windows 回读

沿用第一步 PowerShell 会话。将 Mac 生成的 `exchange` 目录复制到 `$dest\exchange`，检查其中报告的 `os` 是 `macos`，`stage` 是 `edit`。

```powershell
$env:ORANGE_EXCHANGE_IN = Join-Path $dest 'exchange/studio.orange-scene'
$env:ORANGE_EXCHANGE_STAGE = 'verify'
$env:ORANGE_EXCHANGE_OUT = Join-Path $dest verify
cargo test --locked -p orange-streaming --bin orange-streaming scene_studio::tests::native_scene_exchange -- --exact --ignored --nocapture
Get-FileHash $env:ORANGE_EXCHANGE_IN,(Join-Path $dest 'verify/studio.orange-scene')
```

确认两份摘要一致。再导入手工编辑的包，核对尺寸、裁剪、文字、图层顺序、效果、原始视频和角色标识，以及摄像头需要显式重绑。系统字体可能造成字形差异。保存各端系统与架构、实际应用运行画面和差异记录。同机三个临时目录只验证传输机制，双系统验收要求两台真实系统的证据。

### 4. 生成离线对照页

把三阶段的自动测试目录放在同一目录下，依次命名为 `send`、`edit`、`verify`。运行 `node tools/test-support/scene-exchange-report.mjs 证据目录`。脚本核对场景清单、改动位置、场景包哈希、24 张预览图的尺寸与命名，生成 `exchange.html`。用浏览器本地打开即可切换角色、方向和阶段。平台信息来自每次运行时的记录。

## Windows 编辑窗口回归

先构建发布程序并关闭之前打开的独立编辑窗口。设置 `$env:ORANGE_SCENE_MOVIE = 1` 会将项目校准 MP4 写入临时草稿并检测橙色标记移动，默认使用程序生成的测试信号。下面的测试在临时目录使用默认草稿。它只采集测试子进程自己的窗口，检查预览色条，等待采集线程释放，再请求关闭窗口并检查子进程退出码。输出图片必须使用新文件名。退出日志中同时核对采集进程和工作台退出状态。

```powershell
cargo build --locked --release -p orange-streaming
$env:ORANGE_SCENE_DESKTOP = (Resolve-Path target/release/orange-streaming.exe).Path
$evidence = (New-Item -ItemType Directory -Path ("target/window-" + [guid]::NewGuid().ToString("N"))).FullName
foreach ($run in 1..5) {
    $env:ORANGE_SCENE_WINDOW_PNG = Join-Path $evidence "frame-$run.png"
    cargo test --offline --locked -p orange-streaming --bin orange-streaming scene_studio::tests::release_scene_studio_window -- --exact --ignored --nocapture --test-threads=1
    if ($LASTEXITCODE -ne 0) { throw "第 $run 轮窗口采集失败" }
}
```
