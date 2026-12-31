# 独立场景制作与跨电脑移交

在「场景草稿」旁打开[场景速览](scene-overview.md)，按名称、编号或来源类型查找已保存的横竖屏布局。选择场景只会更新预览，核对后再单独切入节目。

## 从示例新建

打开「房间管理 → 从示例新建…」或「房间移交」。可离线查看[内置的三个示例房间](starter-rooms.md)及横竖屏布局。核对后点「校验并创建新房间」。原房间保持打开。切换前先处理未保存草稿并另存临时提词。

## 本机资料管理

在顶栏点击「资料管理」，独立的管理窗口可以在关闭工作台后继续运行。仅校验备份时可保持工作台打开。新建备份和还原时，请先保存草稿、结束所有输出并关闭其他窗口。在 Windows 上也可从开始菜单打开「Orange Streaming 资料管理」。在 Mac 开发版上，如果应用安装在“应用程序”目录，可在终端运行以下命令。

```sh
"/Applications/Orange Streaming.app/Contents/MacOS/orange-streaming" --profile-manager
```

- 点击「新建备份」并选择私有存放目录，程序会创建独立子目录并校验。请保护好整个备份目录。外部录像、团队 PostgreSQL 和引用的外部角色目录需另行备份。
- 点击「选择备份并校验」，选中含 `orange-profile.json` 的目录。核实来源和版本，点击「还原这份备份」并确认。还原会先核对清单和暂存文件，有旧资料时整目录改名为同级的 `Orange-Original-日期时间-随机编号`。不要在操作完成前拔盘或强制退出。若程序提示上次还原中断，先确认保护目录的内容，再选择放回原件或保留两份资料。
- 仅用于同系统原用户。备份可能含私人资料和系统加密的凭据，摘要不证明来源可信。跨电脑制作请使用场景包或房间移交包。Mac 原生资料管理仍需实机验收。

### 在隔离资料目录复验

先执行 `cargo test --workspace --locked --bin orange-streaming profile::`。覆盖备份损坏、校验后清单被替换、后台占用、旧房间文件锁、目录冲突、两次改名之间的中断及确认按钮。发布物测试只使用新建的临时用户目录。将 `ORANGE_TEST_PROFILE_EXE` 指向可信的当前版本桌面程序，运行以下命令。Mac 原生构建脚本会使用应用包内的程序自动运行第一项。

```powershell
cargo test --locked -p orange-streaming --test profile_package -- --ignored --nocapture
cargo test --locked -p xtask --test windows_msi extracted_profile_manager_and_offline_upgrade -- --ignored --exact --nocapture
```

第二项只适用于 Windows。可另将 `ORANGE_TEST_OLD_PROFILE_EXE` 指向旧版解包的桌面程序，验证旧版创建的备份。测试只查找并关闭自己启动的应用窗口，不安装 MSI。实际安装、快捷方式、回退和断电恢复需在隔离机器上另行复验。

Use [room image replacement](image-replacement.md) to change selected stills and individual slideshow pages in one reversible edit. Review both layouts before taking a changed draft live.

## Small windows and wrapped controls

The independent editor measures the space left below the preview controls in the scrolling viewport. A second toolbar row or the Mac capture notice reduces the preview height without changing the selected aspect ratio or the programme resolution. Scrolling moves the editor as a unit. In a crowded scene you can still scroll to the canvas and use **转到图层属性** and **返回画布**.

Run `cargo test --locked --bin orange-streaming -- dock_resize --nocapture` to exercise both notice states on either desktop. The test checks the actual image bounds against the clipping rectangle and keeps the recording and destination controls usable.

## 制作与监看

在当前场景点[复用图层](../packaging/windows/studio.md#复用场景中的图层)，可从同一房间里的场景批量加入图层。选择当前场景可原位复制。

在画布上[裁剪来源](../packaging/windows/studio.md#在画布上裁剪来源)，先预览取景，确认后仅应用到当前画幅。

需要一次摆放多个图层时，打开[多选排版](layer-arrangement.md)，调整后点「应用排版」，再单独切场。

在画布上[缩放和对齐图层](../packaging/windows/studio.md#在画布上缩放和对齐图层)。拖动控制点调整大小，按住 Shift 拖角保持比例，按 Esc 取消。

在预览画布上[框选来源区域](../packaging/windows/studio.md#遮挡来源中的局部区域)后，黑色遮挡会跟随原画面。移交包内的图片和视频仍是未遮挡的原件。

点「添加动效示例」可打开内置的[橘色日出暖场](../assets/templates/OrangeDawn.orange-scene)。用[图层动效与关键帧](../packaging/windows/studio.md#图层动效与关键帧)分别设置横竖屏上的位置、大小和透明度。

在本地音频或视频图层上可设置[素材淡入淡出](../packaging/windows/studio.md#素材淡入淡出)。画面和声音分别控制，每次循环都按所选区间执行。

顶栏的「录制与推流」可以展开或收起右侧控制栏。实际输出和预览分别操作。窗口较窄时，图层按钮合并在「+ 添加图层」菜单，属性区在画布下方。展开调音台和主持设置后可拖动窗口。详见[工作台布局](studio-output.md#工作台布局)及[磁盘空间与保留](studio-output.md#磁盘空间与保留)。

勾选「对比净版录像」可同时检查完整草稿和移除指定图层的画面。开播时要另行选择[净版录像](../packaging/windows/studio.md#净版录像)。

## 第一次试录

1. 打开 Orange Streaming。在 Windows 的「直播间总览」或独立场景制作顶栏点「本机试录 10 秒」。Mac 开发版直接在场景制作顶栏操作。
2. 首次可用横屏 720p、25 fps。计划在其他盘录像时点「选择试录目录」。按「开始本机试录」，看彩条、移动标记和进度。每秒的同步提示音只录入文件，不通过扬声器播放。试录不调用模型、摄像头、麦克风、系统声音或推流账号。
3. 结束后程序自动回读 MP4，核对闪帧和提示音。查看平均帧率、音画绝对偏差 P95 和磁盘写入情况。可「另存样片」或「保存报告」。关闭面板或重新选择规格会清理本次临时文件。试录不写入个人场次记录，也不修改原有输出设置。
4. **普通直播**　点「制作普通节目」或进入「独立场景制作」。添加窗口、图片或本地媒体，分别看横竖屏预览。打开「录制与推流」先只选录像，回放确认后再添加平台。无需 OBS 或语言模型。
5. **虚拟主持**　Windows 可点「排练虚拟角色」预听台词，选择监听设备和可选的本机模型。在独立工作台选择形象，添加角色图层，打开「虚拟主持」并确认节目单。已有编码节目可通过「直播中控」或独立窗口的「外部 RTMP」接入。

请避开正式播出运行试录。若目录不可写或空间低于预留值，选择其他磁盘重试。帧率偏低可改用 540p 或 25 fps。通过本机试录仍需用实际来源和目标平台检查观看效果。

### 命令行试录与发布包复验

桌面程序支持 `--check-programme 新报告.json`。默认在报告目录中做约十秒的横屏 720p25 试录，只保留 JSON。加 `--portrait` 改为竖屏，加 `--30fps` 改为 30 fps，加 `--1080p` 改为 1080p。加 `--keep-sample` 才会另存同名 MP4，已存在的文件不会被覆盖。请使用新文件名。在 Windows 安装目录打开 PowerShell，运行下面的命令。

```powershell
$report = Join-Path $env:USERPROFILE "Orange-trial-$([guid]::NewGuid()).json"
$job = Start-Process -FilePath (Resolve-Path .\orange-streaming.exe).Path -ArgumentList @('--check-programme', ('"' + $report + '"'), '--keep-sample') -Wait -PassThru
if (Test-Path -LiteralPath $report) { Get-Content -Encoding utf8 -Raw -LiteralPath $report | ConvertFrom-Json }
if ($job.ExitCode -ne 0) { throw '本机试录未通过，请检查报告或文件名' }
```

每次新建临时资料目录，使用单个测试图层和本机编码器。检测包括目录试写、实时预览、录像正常收尾与整段解码。通过条件为至少 5 次不同的有效预览且覆盖至第 8 秒之后、录像时长距 10 秒不超过 1 秒、至少 9 对同步事件、无缺失且绝对偏差 P95 不超过 100 ms。帧率另取至少 7 个采样窗口，平均值至少达到选择帧率的 95%。这是短时检查，不能代替长播或实机联调。

开发者在项目根目录运行以下命令，可从本次本机构建的 MSI 提取文件，与发布目录及操作指南逐个比对。脚本使用本地 WiX、Node.js 和 FFmpeg。复验目录中保留解包文件、两个样片和 `verified.json` 供检查。

```powershell
cargo xtask package-windows
$env:FFMPEG_BIN = (Resolve-Path target/interop/tools/ffmpeg/ffmpeg-9.0.2-essentials_build/bin).Path
$meta = cargo metadata --locked --no-deps --format-version 1 | ConvertFrom-Json
$version = ($meta.packages | Where-Object { $_.name -eq 'orange-streaming' }).version
$msi = Join-Path $meta.target_directory "installer/OrangeStreaming-$version-x64.msi"
node tools/test-support/programme-trial.mjs $msi "target/interop/msi-trial-$([guid]::NewGuid())"
```

解包检查不会注册 MSI，也不验证开始菜单。正式安装演练从 0.2.50 起在启动安装目录的应用后再执行一次本机试录。Mac 开发构建也会运行包内程序，结果保存在构建输出目录的 `programme.json`。[Windows 解包复验结果](evidence/windows-0.2.50-programme.json)

### 排查试录帧率偏低

在试录结果中展开「每帧处理耗时」。25 fps 每帧有 40 ms，30 fps 约为 33.33 ms。列表显示从开播到最后一次帧率上报时的累计帧数、超过单帧时间的次数、最慢一帧的处理时间和三个阶段的平均耗时。

| 阶段 | 包含的工作 | 出现较高读数时 |
|---|---|---|
| 输入与音频 | 读取来源、准备角色数据、混音和音频编码 | 核对输入缓冲、音频自检和其他程序负载 |
| 合成与预览 | 绘制、叠加、预览、监听和异步编码提交 | 降低画面规格再试，比较相同帧率下的耗时 |
| 编码与分发 | 同步编码或等待异步编码、向发送及录像队列交付数据 | 查看平均帧率和队列峰值，另查最长单次写盘时间 |

记录的是节目线程的实际耗时，不包括等待下一帧、后台写盘和接收端播放。超时帧数不能直接当作丢帧数。报告中的 `frame_work` 使用微秒，`fps_samples` 保存每次不同帧率上报的读数。试录要求至少七次有效上报，平均帧率达到目标的 95%，另行核对预览、音画同步和文件完整性。若程序在采集到读数前退出，报告可能只有失败原因。

Mac 的 VideoToolbox 编码器会请求[源像素缓冲池](https://developer.apple.com/documentation/videotoolbox/vtcompressionsessiongetpixelbufferpool(_:))，逐帧取得可写的 BGRA 缓冲，检查实际尺寸、行距与像素格式。系统未提供池时沿用单独申请缓冲的路径。托管原生编码测试另行检查是否取得池。

## 打开编辑器

For an inset, title or transparent presenter, open **图层效果** to [add a shadow or glow](layer-shadows.md). Check the opposite orientation and the clean recording before taking the scene.

Windows 在工作台顶栏点击「独立场景制作」，或运行 `orange-streaming.exe --scene-studio`。macOS 开发版直接进入场景制作。两端共用编辑器、场景包、图片与媒体校验、文字合成、预览和角色渲染协议。这个窗口使用独立的历史目录，不读取既有房间的凭据和排期。只有在「录制与推流」中检查并确认设置后才开始输出。[独立输出与收尾](studio-output.md)

独立窗口在 Windows 上优先使用 Direct3D 12，在 Mac 上配置 Metal。运行 `orange-streaming.exe --scene-studio --opengl` 可在 Windows 使用备用显示方式。部分系统无法通过窗口采集读取 OpenGL 画面。Windows 直播间总览和资料管理也跟随这项选择。直接运行时可用 `--opengl` 或 `--profile-manager --opengl`。此选择不改变推流或录像的编码方式。

首次打开可看到两份测试信号草稿。选择「导入场景包」追加一个场景，或新建场景后添加图层。在「横屏 16:9」和「竖屏 9:16」分别设置位置、裁剪、可见状态与效果。选中图层可直接拖动。独立窗口可选择小橘、赤栗、榛果、Seed-san 或本地角色包目录。版本不匹配时必须明确选择替换，原图层保留至确认更换。

- Windows 草稿目录是 `%LOCALAPPDATA%\Orange Streaming\SceneStudio`。macOS 使用 `~/Library/Application Support/Orange Streaming/SceneStudio`。
- 每个目录只允许一个编辑窗口写入。自动保存先验证场景，再写入同目录临时文件并替换 `draft.json`。需要备份时先结束全部输出，关闭编辑窗口，再使用资料管理创建备份。草稿损坏时不会自动重置。
- 缺少采集绑定、角色或媒体预览时，选择「导出场景模板」。所有引用的原始图片和音视频仍要通过内容校验，隐藏图层也会打包。保存到新文件名，不覆盖原包。包内保留角色摘要，另行移交有权分发的角色包。
- 导入后，设备位置显示占位。没有授权时不会自动采集其他来源。请在播出电脑重新选择摄像头、显示器、窗口和角色，核对音轨、字体、素材播放和两个画幅，再用直播中控开播。导入独立草稿不改变正在播出的场景。

## 只移交布局

点「纯布局…」可以[只导出场景设计](asset-free-layouts.md)，不传原始文件、角色摘要和文案。接收端勾选场景，核对排版并填入本机内容。完整场景包和房间包仍会携带原始素材。

## 房间移交

**随房间移交轮播**　独立工作台会预选「包含本房间保存的轮播」。展开清单可核对顺序、轮数和等待条件。编辑中未保存的修改不会打包。已保存的版本与场景内容不一致时，面板会提示本次不包含轮播。需要一起移交时，先回到「录制与推流 → 场景轮播」核对并保存，再重新打开导出面板。

含[随场素材淡变](../packaging/windows/studio.md#随场素材淡变)的轮播要求 0.2.152 或更新版本。只移交目标比例与时长。现场接管记录不会随列表移交。

卡组默认不随房间移交。移交带随场卡片的轮播时，先勾选「同时移交已保存的卡组和文字原文」，再勾选「包含本房间保存的轮播」。请核对整组原文。两项都选且包含随场卡片时需使用 0.2.104 或更新版本打开。卡组和轮播的关联失效时，请重新选择并保存轮播。带卡组但没有随场卡片的房间包至少需要 0.2.103。未附卡组但带场景轮播的房间包至少需要 0.2.98。若使用白场、上下擦除、推移、左右开合或圆形转场，接收端至少需要 0.2.101。若使用自选色转场，接收端至少需要 0.2.168。给旧版使用时取消勾选这两项即可导出原格式，不影响本地保存的列表。Windows 房间也能移交已保存的轮播和卡组。若轮播引用的场景或卡片已变化，请先重新核对并保存。没有勾选卡组或轮播时仍按原格式导出。收件人导入时可以展开核对，只有校验通过才会创建新房间。

房间包 `.orange-room` 适合将旧 Windows 房间带到独立工作台，也可用于 Windows 和 Mac 之间的整房间移交。只需交换一个场景时，继续使用 `.orange-scene`。

1. **从旧 Windows 房间导出**　选择房间并保存修改，点顶栏「导出房间包」。在独立工作台，点「房间移交 → 导出当前房间」。核对房间名、场景、节目和视频规格。导出使用打开移交面板时已保存的内容。
2. **核对分享范围**　包内有全部场景、横竖屏布局、隐藏图层的原始素材、开场词、节目单、已审核与未审核资料、角色设定、内置暂停提示和已保存的视频规格。请检查文字及原件中可能含有的私人信息。默认仅传递角色版本。勾选「同时打包引用的自定义角色原件」前须确认有权分享。内置角色由接收端按版本匹配。
3. **另存并移交**　选择一个尚不存在的文件名。推流目标、接流码、团队口令、设备绑定、音色标识、硬件编码器标识、录制路径、录像和场次历史不作为房间设置转移。房间包未经加密，校验只能检查内容是否一致。请使用可信传输渠道。
4. **导入到独立工作台**　点「房间移交 → 选择房间包」。检查清单和包大小，填写不重复的新房间名，点击「校验并创建新房间」。导入会先校验，再登记新房间。取消和失败不会替换原房间。若在登记前中断，已入库的共享原件可能保留。
5. **核对后再播**　关闭移交面板，打开「房间管理」选择副本。重新选择摄像头、窗口或显示器。含角色的场景可点「匹配场景角色」。没有安装同版角色时需另行选择同版角色包。在没有角色图层的场景也可匹配旧房间的首选角色，再点「+ 虚拟形象」。打开「虚拟主持」后，若原来指定了音色，请选择本机音色或明确确认默认音色。原语速和音高保留。每场需重新确认主持、混音、备用画面、录像和推流目标。

原 Windows 房间和独立工作台副本互不覆盖。后续修改需再次移交到新房间。回到原电脑时仍在独立工作台导入。原有账号和历史记录请用同系统的资料备份保存。

## 本机多房间

Windows 直播房间可以在「总览」里[同时监看本机多间房的节目](room-multiview.md)，独立工作台的房间仍在自己的窗口管理。

从顶栏「房间管理」新建房间或重命名当前房间。新房间从默认场景开始。默认仍打开 1 号房间。指定已有房间时使用 `--scene-studio --studio-room 2`，将数字改为列表中的房间编号。目录中的显示名称不会成为文件路径。

- 本窗口空闲时可确认切换。未保存的节目单、试录、文件处理或正在播出会阻止切换。目标房间已被占用或者草稿损坏时，保留原房间。
- 已经[转入后台](studio-output.md#后台继续和接回)的房间可点「接回后台」。原编辑窗口仍打开时草稿锁会阻止重复接管。工作台只连接原媒体进程，不重新开播。草稿损坏或无法重开时，可使用[资料管理中的后台控制](studio-output.md#草稿无法打开时管理后台播出)。
- 使用「新窗口打开」可以并行输出。每个房间有独立的草稿锁、媒体进程、会话、采集授权与控制凭据。房间列表按场次记录刷新时长和发送状态。状态滞后时请在对应窗口与观看端核对。「场次与录像」按当前编号查询。两个窗口共享同一台电脑的编码、设备和磁盘资源，实际容量需在目标机测量。
- 1 号房间继续使用 `SceneStudio` 根目录的 `draft.json`、`presenter.json` 和可选的 `playlist.json`。新房间使用 `rooms/<编号>/`。同一操作系统用户的房间共享内容寻址素材库和场次数据库。目录清单 `rooms.json` 在首次新建或更名时生成。使用「保存本房间视频规格」写入本房间的 `video.json`，不会保存平台密钥。备份时先结束后台输出并退出所有窗口。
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

## 定位预览

每路预览素材都有时间轴。可拖到目标位置、输入原片时间，或从字幕条目跳到对应画面。定位会暂停该图层，之后可选取入点、出点或对齐字幕。详见[定位操作](../packaging/windows/studio.md#定位草稿中的素材)和[复验步骤](media-seek.md)。

## 素材选段

视频和音频图层可以[设置播放区间](media-trim.md)。暂停预览后可以取当前时间作为入点或出点。重播、循环、转场预演和片尾切场按选段执行。移交包包含完整原片，见[操作说明](../packaging/windows/studio.md#设置素材播放区间)。

## 图片轮播

用「+ 图片轮播」添加 PNG 或 JPEG，在同一层设置各张时长、顺序和结束方式。开播后也可[暂停和手动翻页](../packaging/windows/studio.md#添加图片轮播)。

在独立工作台可以[让图片播完后自动切场](../packaging/windows/studio.md#图片播完后切场)，也可以将图片结束设为场景轮播的等待条件。

## 滚动文字

点击「+ 滚动文字」添加公告条，也可在文字图层上开启滚动。可设置左右方向、速度、循环间距、底色和单次播放，详见[滚动文字操作说明](../packaging/windows/studio.md#添加滚动文字)。

在「播出文字」中可[临时替换标题、隐藏文字或重播公告](../packaging/windows/studio.md#播出中更改文字)，修改只在本次出场生效。

## 视频字幕

选择 MP4 图层后可添加 [SRT 字幕](media-subtitles.md)，用暂停画面对齐时间，再分别设置横竖屏的字号与位置。字幕原文件随场景包和房间包移交，分享前请核对全文。详见[操作步骤](../packaging/windows/studio.md#为视频添加-srt-字幕)。

## 预览视频和试听

点击「+ 视频 / 音乐」选择 MP4、WAV、MP3 或 M4A。使用「暂停」「继续」「从头播放」控制草稿。隐藏视频画面不影响素材声音。独立编辑器默认关闭试听，勾选「送入监听」后可点击「试听素材」。表头显示是否已开启，电平条显示送入监听的素材混音峰值。试听音量不会修改素材的推流或录像音量。换场景、增减素材或更换文件后需重新开启。系统声音可能被同时直播的应用收录，建议先下播再用耳机检查。

在编辑器底部展开「检测 MP4 音画同步」，选择使用本软件色条和测试音录制的文件，可快检前 120 秒或逐帧检测最多 24 小时。参见[媒体测试和校准片](native-media.md)。

## Check all capture layers in a room

Use the [capture binding list](capture-bindings.md) to navigate missing inputs and reuse a checked preview on selected layers in other scenes. Review the camera settings, inherited masks and interruption rules before confirming. A selection changes only the local draft. Check each preview separately before taking it.

## 检查并选择采集来源

「窗口采集自检」会单独打开测试色条，在放大前后分别检查运动。添加采集图层后点击「选择窗口」「选择显示器」或「选择摄像头」，再选中实际来源。选择过程中可取消。解除所有预览绑定后，撤销不会重新打开设备。[操作、授权和实机验收](native-capture.md)

独立编辑器的「调音台」可以连接麦克风与系统声音，预演三路混音，试录并保存 WAV。若使用「解除全部预览绑定」，请留意它只影响画面来源。音频输入及试听需使用「断开预览音频」。[声音设置、回声防护和试录](sound-desk.md)

Mac 开发包暂以 macOS 14.0 为最低构建目标。独立工作台、媒体进程和角色进程均有 Mac 构建路径，已接入媒体输入、H.264、AAC、录像、RTMP 输出和[本机外部接流](studio-output.md#外部-rtmp-接流)。两端共用独立工作台的本机多房间管理。已接入[本机按键语音提问](studio-output.md#中文语音提问)的权限和离线识别路径。两端共用团队工作台，已接入 Windows 旧房间的内容移交。Mac 端启动、权限、编码、实际画面与声音仍需原生验证。

## 轮播随房间移交复验

在 Windows 工作区根目录准备 FFmpeg 和免安装版。第一组会把合成的旧房间包和带轮播的新房间包分别送出、修改和回读。这里用 `rehearsal` 在 Windows 模拟中间编辑步骤。GitHub 原生任务另在 Apple 芯片与 Intel Mac 上执行编辑，再交回 Windows 核对。下面的同机结果不能用于判定 Mac 通过。

```powershell
$exchange = "target/interop/room-playlist-098"
node tools/test-support/native-handoff.mjs send windows $exchange
node tools/test-support/native-handoff.mjs edit rehearsal $exchange
node tools/test-support/native-handoff.mjs verify rehearsal $exchange
```

第二组把两个独立房间移交到临时资料目录，再备份并还原到新的空目录。删除测试源后从恢复的列表启动，核对开播前和核对轮播前均未自行切场。接回后台并逐帧复核横竖屏与本机录像。每次复验需要新的空目录。

```powershell
$env:ORANGE_TEST_MEDIA_WORKER = (Resolve-Path target/portable-0.2.188/orange-media-worker.exe).Path
$env:FFMPEG_BIN = (Resolve-Path target/interop/tools/ffmpeg/ffmpeg-9.0.2-essentials_build/bin).Path
$env:ORANGE_OUTPUT_TEST_HOME = (New-Item -ItemType Directory -Path target/interop/restore-playlists-098).FullName
cargo test --locked -p orange-streaming --bin orange-streaming production::tests::rooms::restored_playlists_require_confirmation_then_follow_the_transferred_media -- --ignored --exact --nocapture
node tools/test-support/scene-playlist.mjs $env:ORANGE_OUTPUT_TEST_HOME restored
```

## 旧房间移交复验

以下步骤只处理自动生成的测试房间。真实房间请用[房间移交](#房间移交)面板。测试在新目录创建旧版 SQLite 样本，放入图片、隐藏视频、摄像头占位、2D 和自定义 GLB、主持设置与商品资料。旧库包含模拟敏感字段，用于检查未导出这些字段。请使用同版本代码和新的空目录，在项目根目录执行。

### 从 Windows 导出

```powershell
$work = (New-Item -ItemType Directory -Path "target/interop/rooms-$([guid]::NewGuid())").FullName
$env:ORANGE_ROOM_STAGE = 'send'
$env:ORANGE_ROOM_OUT = Join-Path $work 'send'
cargo test --workspace --locked --bin orange-streaming scene_studio::transfer::tests::native_room_handoff -- --ignored --exact --nocapture
```

### 从 Mac 返回

将 `send/room.orange-room` 传给 Mac，提供文件绝对路径。在 Mac 源码根目录运行原生开发构建。

```sh
ORANGE_TEST_ROOM_IN=/absolute/path/room.orange-room sh packaging/macos/build.sh
```

脚本导入到临时资料目录，核对画面布局、素材、商品、音色待确认状态和无设备绑定，修改开场词、字幕、竖屏裁剪和横屏角色位置，再打开保存的副本导出。将构建输出的 `edit` 目录整个复制到 Windows 的 `$work` 下。若另设 `ORANGE_TEST_STUDIO_SPEECH=1`，还会用本机中文音色测试迁移后录像。

只有 Windows 时可在同一台机器运行中间编辑步骤。报告会记录实际执行系统，这种结果不能算 Mac 迁移验收。

```powershell
$env:ORANGE_ROOM_STAGE = 'edit'
$env:ORANGE_ROOM_IN = Join-Path $work 'send/room.orange-room'
$env:ORANGE_ROOM_OUT = Join-Path $work 'edit'
cargo test --workspace --locked --bin orange-streaming scene_studio::transfer::tests::native_room_handoff -- --ignored --exact --nocapture
```

### 回读和播出

在 Windows 原 PowerShell 窗口继续，或将 `$work` 设为已有 `send` 和 `edit` 两个目录的绝对父路径。需已安装中文音色、Node.js 和 FFmpeg。测试先验证未绑定的摄像头不能直接开播，再移除采集层，确认默认音色并切入角色。只录制到临时目录。

```powershell
$env:ORANGE_ROOM_STAGE = 'verify'
$env:ORANGE_ROOM_IN = Join-Path $work 'edit/room.orange-room'
$env:ORANGE_ROOM_OUT = Join-Path $work 'verify'
cargo test --workspace --locked --bin orange-streaming scene_studio::transfer::tests::native_room_handoff -- --ignored --exact --nocapture
cargo build --release --locked -p orange-media-worker -p orange-avatar-worker
$env:ORANGE_OUTPUT_TEST_HOME = (New-Item -ItemType Directory -Path (Join-Path $work 'playback')).FullName
$env:ORANGE_TEST_MEDIA_WORKER = (Resolve-Path target/release/orange-media-worker.exe).Path
$env:ORANGE_ROOM_EDITED = '1'
$env:FFMPEG_BIN = (Resolve-Path target/interop/tools/ffmpeg/ffmpeg-9.0.2-essentials_build/bin).Path
cargo test --workspace --locked --bin orange-streaming production::tests::host::migrated_room_plays_only_after_explicit_binding -- --ignored --exact --nocapture
node tools/test-support/room-handoff-report.mjs $work $env:ORANGE_OUTPUT_TEST_HOME
```

独立核对工具校验包头、素材去重、每个原件摘要和回传前后的清单差异。对录像检查编码规格、首段静音、切场后的画面变化和声音。报告的 `mac_native_edit` 仅标明中间步骤是否记录为 macOS，不能证明签名安装、真实设备或平台播放效果。[Windows 本机样本](evidence/windows-0.2.47-room.json)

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

安装原生 Rust 工具链和 Xcode 命令行开发工具。在 Mac 源码根目录用收到的文件绝对路径运行下列脚本。脚本仅构建本机架构，先跑共享模块测试，再将编辑器、媒体进程与角色进程放在同一个应用包内，检查架构并作本机临时签名。产物保存在 `target/installer/mac-*`，未做 Developer ID 签名或公证。省略参数时只生成本机起始样例。正式发布人员可另行选择[签名和公证](release-signing.md#macos)。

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
