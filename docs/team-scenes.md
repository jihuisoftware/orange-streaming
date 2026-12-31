# 团队场景交付与复验

## 使用顺序

1. 从本机「直播中控 → 场景制作」导出一个已核对的场景。含音视频、图片、文字和隐藏层的包会包含原始素材。确认团队有权接收和分发这些内容。
2. 在「团队工作台」打开房间，展开「团队场景库」。选择包时工作台先建立临时副本并验证内容。确认后发布。只读成员可以列出和下载本团队的场景。下载后在本机工作台用「导入场景包」继续编辑。
3. 选择主场景，可再选择一个不同的静音备用场景。普通场景不需要角色或 AI。带可见虚拟形象时，先发布匹配版本的团队角色或选用对应的线路默认角色。备用场景不能带可见角色。需要摄像头、窗口或显示器时，先按下方步骤在节点绑定。备用场景不能包含活动采集层。
4. 在排期中确认房间版本、线路和节点状态。节点没有匹配的媒体进程时不能领取场景任务。线路没有默认角色时可省略配置中的 `actor`，此时必须选择主场景或团队角色才可排期。角色版本冲突要先重新选择。提交后房间选择的改变只作用于新排期。
5. 播出中需要临时遮挡画面时，运营或管理员在团队直播中控点击「切到静音备用场景」。未指定备用或备用准备失败时，使用「切到静音暂停画面」。横竖屏使用同一节目时钟，连接保持。切换取消当前播报，暂停节目单，备用期间无法插播。等节点回执后核对预览与画面版本。平台观看仍需单独核对。
6. 主场景素材在后台继续播放。确认可以公开当前画面和声音后，点击「恢复主场景…」和「确认恢复主场景」。可按 Esc 取消。场次、执行代次或画面版本已变时重新核对。恢复后再发新的播报。
7. 节点接管涉及租约超时和重新推流。新节点先发送冻结的静音备用场景或内置暂停画面，主场景已准备好时可按上一步恢复。不会自动重放上一代开场词、商品段落或旧对话。若主包损坏或未完成预载，需修复后重新排期。

场景开播后，管理员和运营人员可在[团队直播中控调整素材音量](../packaging/windows/team-service.md#团队素材音量)。无需主持角色。从备用恢复主场景时，可以[选择沿用现有音量、保持素材静音或从零淡入](../packaging/windows/team-service.md#恢复主场景时选择素材音量)。详见[控制协议与本地复验](team-media-fades.md)。

## Check stored packages

Use [saved room verification](booking-checks.md#verify-a-saved-rooms-packages) before a booking or after a database restore. The operator can check the primary scene, backup and team actor in one pass. Any mismatch is shown separately from scheduling and device readiness.

## 团队场景包续传

发布或下载时可在当前任务中暂停和继续。短时断线会自动重试。已提交的版本不受取消操作影响，请刷新团队库确认。详见[工作台操作](../packaging/windows/studio.md#发布团队场景)、[代理与临时空间](../packaging/windows/team-service.md#团队场景包续传)和[传输协议及复验](team-transfers.md)。

## 提交前检查排期条件

运营人员可在[团队排期中核对时间、资源和预计费用](../packaging/windows/team-service.md#提交前检查排期条件)。服务会分别核对各执行端的场景协议、授权、音色与可选模型报告。[开发说明和复验](booking-checks.md)

管理员可以[检查维护影响](node-maintenance.md)，核对本团队受影响的排期、候选节点和共用备用节点的情况。

## 在节点授权采集

普通素材不需要这个步骤。主场景包含可见摄像头、窗口或显示器时，先发布场景，复制「团队场景库」里该版本的 64 位摘要。用新版本程序在受信任的播出节点前台终端运行以下命令，替换线路文件及摘要。

```powershell
.\orange-team-server.exe playout 'C:\OrangeConfig\route.json' --bind-scene '替换为场景完整摘要'
```

1. 核对团队、房间、线路、场景及摘要。逐层选择本机来源编号。显示器会包含通知及其他窗口。确认所有内容均可公开后，在终端输入 `BIND`。不要在共享的终端记录中保留私人窗口标题。重定向输入或错误输出时程序会拒绝绑定。
2. 授权限当前执行进程、线路和场景版本，适用于进程运行期间匹配的排期。没有一次授权自动覆盖另一台机器的机制。变更场景包或重新启动程序后需重新绑定。Ctrl+C 停止本进程并解除本机授权。不会启用麦克风或系统音频。
3. 工作台选定主场景，建议另选不含活动设备和可见角色的备用场景。刷新排期，确认所选线路有已授权的在线节点再预约。建议在备用节点也单独授权并核对其真实来源。
4. 进入该场团队直播中控。开播先输出静音备用，采集设备可能已在后台工作。请在节点现场核对具体画面，再由运营人员点「恢复主场景…」并二次确认。来源丢失会自动遮挡并静音，恢复可用后仍保持备用。不会改用其他摄像头、窗口或显示器。
5. 如果没有可用授权、预检失败或原包无法读取，符合协议的节点可以只播静音备用或内置暂停画面。该代次未载入主场景时无法原地恢复。请结束本场、修复依赖和授权，再重新预约。

## 数据、协议与隔离

- 数据库版本 26 支持[查找场次与调整开播时间](rescheduling.md)。
- 数据库版本 27 支持[逐目标音频停发告警](team-audio-alerts.md)，升级前先备份并停播。
- 数据库版本 25 支持[团队告警和确认记录](team-alerts.md)。
- 数据库版本 24 支持[团队选答撤回与停声确认](team-withdrawals.md)。
- 数据库版本 23 支持[团队选答记录](team-answer-history.md)。
- 数据库版本 22 支持[团队人工拟答](team-replies.md)。
- 数据库版本 21 支持[团队候选评论](comment-shortlists.md)。
- 数据库版本 20 支持[接管后的逐路画面核验](recovery.md)，记录独立接收端和平台播放器的首次确认，保留未发送的目标。
- 数据库版本 19 支持[管理员发起的节点迁移](node-transfers.md)，保留场次、原代次、目标与实际接管结果。迁移不会把设备句柄或推流凭据复制到另一台电脑。
- 数据库版本 18 支持[按本场选择优先模型](model-dispatch.md)。原有排期保持原行为，执行记录按代次区分优先匹配、普通分配、超时与接管。
- 数据库版本 17 新增可选模型检查记录。旧线路默认不查询模型服务。
- 数据库版本 16 新增[逐目标发送质量](../packaging/windows/team-service.md#逐目标发送质量与整场导出)，保留版本 15 的执行代次资源记录和版本 14 的用量读数异常记录。旧代次不补填采样或校验结果。升级前备份数据库并统一更新服务、节点与工作台。场景与包分块均使用团队编号和内容摘要作为联合标识。场景发布前后复核成员权限，主场景和备用选择校验房间版本并写入审计。相同内容重复发布不覆盖其他版本。撤权后的新请求被拒绝，分块下载也会重新检查权限。
- 切换请求绑定场次、执行代次及画面版本。媒体进程提交目标画面后回传节目时钟采样点，节点再确认生效。节点处理耗时不含工作台轮询、平台缓冲和观众端网络。回执缺失时先核对当前预览，避免重复操作。
- 对传输内容计算 SHA-256，复用本机场景导入器核对清单、图片和各个媒体文件。单个音视频文件最多 2 GiB，场景包内音视频总计最多 4 GiB，图片和清单另计。数据库以 1 MiB 为单位分块，整包在事务提交后可见。服务端并发传输上限为 4。代理须转发 `/v1/team/scenes/{digest}`，不得记录成员口令和上传正文。
- 线路配置和推流凭据保留在播出节点。节点通过本机媒体程序的 `--scene-protocol` 核对版本，数据库也会阻止旧协议执行进程领取场景代次。未使用角色的场景排期不会携带未使用的开场词和节目单。受理预约检查在线场景协议与角色摘要，实际媒体解码、编码试运行和角色首帧检查在执行端开播前完成。
- 每个执行代次从团队库下载到独立临时目录，逐块检验并在该次专用素材库内导入。准备期间持续续约。离线预检使用本机占位目标。交付推流凭据之前复核租约、停止状态与排期时限。场景包、团队 API 和数据库只保存场景版本和逻辑图层，不保存设备标识。节点通过受管子进程的标准输入传递仅在本次运行有效的绑定。媒体程序要求专用启动参数、全图层中断保护、静音备用起播和有效租约。受管节目仍禁止启用本机录像和音频输入。程序正常退出后自动清理临时目录。强制终止进程可能留下临时文件，运维需核对可用空间和文件访问权限。
- 相同场景在不同代次独立交付，大文件会增加启动时间和暂存空间。新任务需要服务可访问、数据库容量足够且节点能读取依赖。未验证 4 GiB 上限、跨地域网络、物理双节点和用户实际账号。

## 节点接管后的节目单

0.2.112 起，带主持角色的主场景恢复后保持节目单静音。新节点不接收单独填写的房间开场词，不继承旧节点的播放位置。运营人员可[按标题选择起播段落](team-programme.md)，二次确认后从该段开头继续。

## 租约与恢复时长

从版本 13 的数据库开始，新执行代次可以使用短期租约。新节点使用[短期发送许可](../packaging/windows/team-service.md#发送租约和故障接管)。数据库以授权记录为准，过期后在同一事务中结束旧代次、作废控制请求、清除旧预览、释放目标和房间占用，再由符合条件的节点领取。设备授权只属于原进程。重新加入的旧进程无法通过旧代次的心跳或结束回执覆盖新代。

## 复验

在 Windows 开发机准备独立 PostgreSQL 17 工具、FFmpeg、FFprobe 和系统中文语音。测试自行建立临时数据库与成员，使用 127.0.0.1 监听和测试推流码。不要将测试目录中的线路和凭据用于生产。测试程序会终止自己创建的播出进程，并只在临时库中故意损坏一份测试包。

```powershell
cargo xtask package-node
$env:ORANGE_TEST_PG_BIN = (Resolve-Path target/postgres-tests/pgsql/bin).Path
$env:ORANGE_TEST_SCENE_TOOLS = (Resolve-Path target/interop/tools/ffmpeg/ffmpeg-9.0.2-essentials_build/bin).Path
$env:ORANGE_TEST_SCHEDULE_EVIDENCE = (New-Item -ItemType Directory -Force target/interop).FullName
$env:ORANGE_TEST_TEAM_SERVER = (Resolve-Path target/packaging/orange-team-server.exe).Path
cargo test --workspace --locked --test tenancy -- postgres_membership --ignored --nocapture --test-threads=1
```

如需追加本机受保护窗口测试，请在运行上述 tenancy 测试之前，再执行以下命令。测试程序只绑定自己创建的色块窗口。它以测试专用的选择器替代交互输入，真正的节点选举、查库、租约、媒体进程、Windows 采集与双路收流均参与运行。人工选择菜单、实体设备和跨机器网络需要另行复验。

```powershell
$bins = cargo test --workspace --locked --bin orange-team-server --no-run --message-format=json
$exe = $bins | ForEach-Object { $_ | ConvertFrom-Json } | Where-Object { $_.target.name -eq 'orange-team-server' -and $_.profile.test -and $_.executable } | Select-Object -Last 1
if (-not $exe) { throw '未生成节点测试程序' }
$env:ORANGE_TEST_CAPTURE_NODE = $exe.executable
```

测试建立两台未授权逻辑节点，确认团队无法直接启用模板，然后添加拥有测试窗口的第三台逻辑节点。先核对备用首帧，再恢复主场景，隐藏窗口并尝试提前恢复。窗口还原后必须再次确认。最后终止绑定进程，检查未绑定节点能接管并且只发送静音备用。结果见本次临时测试目录的 `node-capture.json`。确认时间按 48 kHz 节目时钟记录，接管等待时间从结束测试节点到观察到替代节点发送计算。

可把 `ORANGE_TEST_TEAM_SERVER` 指向解压后的节点包服务程序。设置 `ORANGE_TEST_OLD_TEAM_SERVER` 为单独保存的升级前版本可验证迁移。设置 `ORANGE_TEST_DESKTOP_PANEL` 为工作台单元测试程序可复核真实客户端上传、下载和本地文件不覆盖行为。设置 `FFMPEG_BIN` 后还会追加旧版排期、账单和双团队四路接管演练。

### 接管计时与隔离检查

设置 `ORANGE_TEST_SCENE_TOOLS` 时，测试还会同时结束某一测试团队的全部执行进程。即使没有该团队的进程再次申领任务，仍在运行的服务也应在独占期结束后释放两路目标和一个房间，清除旧预览和控制状态。测试还会验证迁移前的旧租约仍按原等待期判断。设置 `FFMPEG_BIN` 追加两团队四路演练。若同时设置 `ORANGE_TEST_OPENSSL` 为本机 openssl 可执行文件的完整路径，四路中有两路通过临时的本机 RTMPS 网关。证书只供测试使用。

- `schedule-*/result.json` 中的 `publisher_links` 逐路记录测试转发器接收的连接数、并存连接峰值及前后连接之间的空档。转发器允许并发连接，测试要求并存峰值为 1。两路故障目标应各有两个先后连接，健康目标全程各保持一个。
- `lease_wait_ms` 是旧代次最近一次授权到数据库回收的间隔，`restart_ms` 是数据库回收到新代次首次上报发送的间隔。两者使用数据库时钟。空值表示缺少对应事件。
- `takeover_decode_secs` 用测试控制端的单调时钟，从停止原监督进程到首次能解码备用横屏画面。它与连接空档以及平台播放器缓冲时间是三个不同的读数。
- 另用以下命令验证控制管道仍开着但不再续约的情况。测试发送一次有效续约，再发乱序和超期消息，要求程序在有效期限后退出，且之前的 RTMP 视频连续可解码。使用上文相同的 FFmpeg 工具和解压后的节点目录。

```powershell
$env:ORANGE_TEST_PROGRAM_WORKER = (Resolve-Path target/packaging/orange-media-worker.exe).Path
$env:FFMPEG_BIN = $env:ORANGE_TEST_SCENE_TOOLS
cargo test --workspace --locked --test interop lease:: -- --ignored --nocapture --test-threads=1
```

在 `team-scenes-*` 证据目录中，`primary` 代表普通主场景，`backup` 代表接管后从备用恢复，`host` 代表含透明角色和中文开场的节目，`default` 代表内置暂停画面，`damaged` 代表主包损坏后发送的静音备用。文件名后缀 0 为横屏、1 为竖屏。结果中的接管时长从测试主动终止主进程到控制端观测到下一代开始发送为止。独立解码另行确认收流内容，不能把这个数值当成真实平台播放恢复时长。

使用 Node.js 生成离线回放页。将下方最后一个参数换成本次证据目录。打开其中的 `switches.html`，选择案例、横竖屏和切换事件，按播放键查看切换前后。页面包含全部录像，请按节目素材的权限保管。

```powershell
$env:FFMPEG_BIN = $env:ORANGE_TEST_SCENE_TOOLS
node tools/test-support/team-switch-report.mjs target/interop/team-scenes-1797710985-27364
```

[测试源码](../apps/team-server/tests/tenancy/scenes.rs) · [节点操作指南](../packaging/windows/node-quickstart.md) · [开发进度](progress.md)

## 团队房间取回与还原

[操作步骤](scene-studio.md#在独立工作台使用团队房间)适用于 Windows 和 Mac 独立工作台。取回的内容来自操作时选中的房间版本与面板草稿。确认时核对场景、节目和目标房间名称。排期中的执行版本保持不变。

复验需要 Rust、Node.js、PostgreSQL 17 工具和本机中文字体。请在项目根目录运行。程序通过 Cargo 返回的可执行文件路径启动临时数据库、回环团队服务和桌面测试，不使用现有数据库或真实成员口令。Windows 可指定工具目录，再给出一个不存在的报告文件名。

```powershell
$env:ORANGE_TEST_PG_BIN = (Resolve-Path target/postgres-tests/pgsql/bin).Path
node tools/test-support/team-studio.mjs "target/interop/team-$([guid]::NewGuid()).json"
```

Mac 上可在[原生开发包构建](scene-studio.md#2-mac-原生构建与编辑)时加做团队测试。请把工具目录改为本机绝对路径。

```sh
ORANGE_TEST_PG_BIN=/path/to/postgresql/bin ORANGE_TEST_STUDIO_TEAM=1 sh packaging/macos/build.sh
```

测试包含两团队隔离、成员撤权、并发编辑、数据库备份还原、团队角色下载、主备场景下载与本机资料还原。取消与长度不符的下载均不得创建房间。报告核对副本的场景数、图层数、媒体文件数、角色版本及输出状态，并检查本机副本的两份草稿文件不含测试服务地址和成员口令。Mac 可在构建输出目录查看 `team.json`。原生应用签名、跨系统移交、真实节点间接管和平台观看另外验收。[Windows 0.2.46 样本](evidence/windows-0.2.46-team.json)

## 团队评论隔离与审核复验

Windows 需要临时 PostgreSQL 测试工具、FFmpeg、中文音色和已启动的本机 Ollama。使用运行者提供的本地模型。测试通过本机模拟服务接收虚构评论，不读取真实频道。程序会生成临时数据库及账号，接收器只监听本机回环。请使用空白的证据目录。以下路径示例与上方的测试工具相同。

```powershell
cargo xtask package-node
if ($LASTEXITCODE) { throw "节点构建失败" }
$build = cargo test --workspace --locked --bin orange-team-server --no-run --message-format json
if ($LASTEXITCODE) { throw "评论采集测试构建失败" }
$env:ORANGE_TEST_CHAT_COLLECTOR = $build | ForEach-Object { ConvertFrom-Json $_ } |
    Where-Object { $_.target.name -eq 'orange-team-server' -and $_.profile.test -and $_.executable } |
    Select-Object -ExpandProperty executable -First 1
if (!$env:ORANGE_TEST_CHAT_COLLECTOR) { throw "未找到评论采集测试程序" }
$env:ORANGE_TEST_TEAM_SERVER = (Resolve-Path target/packaging/orange-team-server.exe).Path
$env:ORANGE_TEST_PG_BIN = (Resolve-Path target/postgres-tests/pgsql/bin).Path
$env:FFMPEG_BIN = (Resolve-Path target/interop/tools/ffmpeg/ffmpeg-9.0.2-essentials_build/bin).Path
$env:ORANGE_TEST_TEAM_MODEL = "gemma4:26b"
$env:ORANGE_TEST_SCHEDULE_EVIDENCE = (New-Item -ItemType Directory -Path "target/interop/audience-$([guid]::NewGuid())").FullName
cargo test --workspace --locked --test tenancy -- postgres_membership_revocation_and_draft_isolation --ignored --exact --nocapture --test-threads=1
```

该场次关闭运营人员连续问答的审核开关。点选评论后，中控仍须收到待审草稿。测试分别核对另一团队、只读成员与过期代次的拒绝结果，验证同一问题重复提交只占一次额度。检查收流文件在批准前静音，批准后符合冻结的合成音色和语速，再将实际视频包与已记账帧数核对。这里的节点身份均运行在同一台测试机上。真实授权、物理故障域与长播仍需单独验收。

## 用量异常与接管对账

0.2.56 的临时 PostgreSQL 测试包含两个独立部分。第一部分在隔离库中登记两个逻辑节点，为同一场次写入两代合成数据。测试会尝试提交过期、缺失目标、替换目标、累计值回退、同序号改写 GPU 读数、封存后重报等情况，并核对直播中控、用量明细和 CSV。异常条数使用累计值模拟重试。另有媒体读数解析单元测试。第二部分是上面的真实进程与本机回环实验，启用 `FFMPEG_BIN` 后执行。不要把模拟的拒绝条数当成这次直播发生的异常。

以下命令接续上面的团队评论测试。服务程序直接读取导出的原始文件，不需要重新连接数据库。脚本另用 FFmpeg 和 FFprobe 检查本机接收文件、健康线路和重连段。强制中断的接收文件只统计可读视频包，不据此声称尾部完整。报告保留发送端和接收端的差值。复验升级时，在启动测试前把 `ORANGE_TEST_OLD_TEAM_SERVER` 指向独立解压的 0.2.55 节点包中的服务程序，保留同目录的媒体与角色程序。

```powershell
$schedule = Get-ChildItem -LiteralPath $env:ORANGE_TEST_SCHEDULE_EVIDENCE -Directory -Filter 'schedule-*' |
    Sort-Object LastWriteTime -Descending | Select-Object -First 1
if (!$schedule) { throw "未找到本次排期试验目录" }
& $env:ORANGE_TEST_TEAM_SERVER verify-usage (Join-Path $schedule.FullName 'usage.csv')
if ($LASTEXITCODE) { throw "账单核对未通过" }
node tools/test-support/usage-report.mjs $schedule.FullName
```

[0.2.56 本机对账数据](evidence/windows-0.2.56-usage.json) · [桌面核对与字段含义](../packaging/windows/team-service.md#核对本机账单)
