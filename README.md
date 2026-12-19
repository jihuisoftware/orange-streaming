# Orange Streaming

Rust 原生 Windows 虚拟角色直播工作室。0.1.20 可用 2D 图层角色、Blender 四足动物和 VRM 1.0 人形做中文语音问答，同场输出横竖屏、字幕与商品讲解。团队工作台支持共享角色版本、协作制稿、定时开停播、节点维护与故障接管、远程插播与审核，以及按房间和场次对账。

## 监听本机角色节目

在「角色排练 → 排练监听设备与音量」选择输出设备并试听。开播后，点击本机「直播中控 → 开启节目监听」，可听到送入编码器的节目声音，同时查看跟随设备播放位置的横屏或竖屏画面。耳机或扬声器、音量和静音设置按房间保存。监听连接中断时会重新连接当前场次，关闭监听或离开中控后，节目继续推流。[操作说明](packaging/windows/character-formats.md)

桌面使用 WASAPI 共享输出，将设备位置按设备报告的时钟频率换算为节目采样位置，再选取对应的预览帧。调节监听音量仅缩放桌面输出缓冲区中的样本。[微软 IAudioClock 位置说明](https://learn.microsoft.com/en-us/windows/win32/api/audioclient/nf-audioclient-iaudioclock-getposition)

2026-12-03 在 Windows 开发机使用实际安装的 0.1.20 媒体与角色进程播出同一句中文台词。Realtek 播放设备回环在监听静音、16%、8% 三档下分别测得归一化均方根电平 0、0.0782、0.0521；横竖两个接收端解码该台词时，三档均在 0.06687–0.06700 之间。每路收到 730 个时间戳连续的视频包。桌面预览帧与 WASAPI 输出设备时钟的差值 P95 分别为 76.90、71.83、74.08 ms。

原生面板通过了监听连接断开重连、切换横竖屏、保存输出设备、指定设备缺失后改回默认输出，以及 200% 缩放下窄窗口保持画幅的验证。设备缺失项使用无效端点标识，真实 USB 设备拔插另行验收。证据位于 `target/interop/local-monitor-21232-1796244233191` 的 `desktop-monitor.json`、`receiver-audio.json` 和两路 FLV。

复验本机监听时，将 `FFMPEG_BIN` 设为含 FFmpeg 和 ffprobe 的目录。测试使用临时房间和回环推流地址，在选定的本机播放设备上播测试台词。设置 `ORANGE_TEST_MONITOR_LOOPBACK=1` 会额外测量该播放端点在测试期间的电平汇总。证据目录保存桌面时钟测量和两路测试节目录像。

```powershell
cargo build --locked --release -p orange-media-worker -p orange-avatar-worker
$build = cargo test --locked -p orange-streaming --no-run --message-format=json | ForEach-Object { $_ | ConvertFrom-Json }
$env:ORANGE_TEST_DESKTOP_MONITOR = ($build | Where-Object { $_.target.name -eq 'orange-streaming' -and $_.profile.test -and $_.executable } | Select-Object -First 1).executable
$env:ORANGE_TEST_PROGRAM_WORKER = (Resolve-Path target/release/orange-media-worker.exe).Path
$env:ORANGE_TEST_NATIVE_EVIDENCE = (New-Item -ItemType Directory -Force target/interop).FullName
cargo test --locked -p orange-media-worker --test interop local_monitor_is_independent_of_broadcast_audio -- --ignored --nocapture
```

## 从团队工作台看远端节目

在房间排期里找到正在发送的场次，选择「查看节目预览」，即可切换该线路的横屏、竖屏构图。只读成员也能查看本团队的节目。工作台显示的是节点编码前的静音画面，包含节目时间与执行代次；平台播放器的音画核验有独立记录。运营中控同时显示各目的地在本代次的帧数、媒体字节与重试次数。[团队监看与部署说明](packaging/windows/team-service.md)

2026-12-03 使用实际安装的 0.1.19 团队与媒体进程，在一台 Windows 主机同时播出两个团队的两间房，每房各有横屏与竖屏接收端。六张监看图涵盖两房的首代画面及其中一房接管后的两种画幅。按各路连接起始时间和节目采样位置定位，六张图的预期时间戳均与接收端视频包相同。与解码帧的 RGB 每通道平均绝对误差为 2.23–3.37（量程 0–255）。主执行进程退出后，原生只读监看面板在 2.162 秒内清掉旧画面，随后显示第 2 代的竖屏画面。独立接收端在 34.55 秒时解出备用首帧。已验证其他团队和已撤权成员无法读取画面。证据目录为 `target/interop/schedule-1796242409-24368`。

升级后在播出工作站用同版执行程序重新加载线路，工作台即可取得该线路的画幅清单。复验使用下文的 PostgreSQL 节点调度测试；设置 `ORANGE_TEST_SCHEDULE_EVIDENCE` 后，可在试验目录查看 `remote-preview.json`、对应的 JPEG 和接收端 FLV。安装验收同时运行原生只读监看面板时，还会生成 `desktop-preview.json`。

## 为角色设置人设与音色

在「角色排练 → 当前角色的人设与音色」填写身份、说话风格和背景资料，读取 Windows 已安装的中文音色，再用开场词或对话试听。每个房间按角色包的 SHA-256 保存设置，2D、3D 和 VRM 可以分别配置。本机节目单、直播插播和团队排期都使用所选声音的语速与音高。安排下一场时可继续改稿，当前场次沿用预约时的配置。[操作与节点音色要求](packaging/windows/team-service.md)

2026-12-03 在 Windows 开发机使用实际安装的 0.1.18 验证。2D 卡通角色预约后，把下一场改为电影院售票员。本机 gemma4:26b 在当前场回答「我是星图讲解员，工作在银杏天文台。试播杯的封签词是苹果。」三个事实分别来自冻结的人设、角色背景与已审核商品资料。提问来自本机 YouTube HTTP 接口试验。运营确认台词后，竖屏接收端解码的有声跨度为 221,885 个 48 kHz 采样，与慧慧音色、70% 语速和 115% 音高的独立参考样本相同。要求未安装音色的另一场在节点持续报告心跳期间保持排队，派发次数为零。记录位于 `target/interop/schedule-1796241000-11440`。

3D 狐狸使用康康音色、135% 语速和 90% 音高，节目台词长 6,118 ms；相同参数换慧慧为 6,563 ms，系统默认设置为 8,845 ms。实际两路各收到 186 个视频包和 346 个音频包，暂停期间静音，人工插播后从原采样位置继续。音色、节目时长与收流文件位于 `target/interop/orange-rundown-32264-1796240976393`。原生桌面测试还验证了角色切换、重开房间、指定音色播报与打断。

复验节目单语音时，将 `FFMPEG_BIN` 设为含 FFmpeg 和 ffprobe 的目录，将 `ORANGE_TEST_PROGRAM_WORKER` 指向与角色进程同目录的发布版媒体进程，再运行以下测试。安装验收也可以通过 `ORANGE_TEST_INSTALLED_RUNDOWN_TRIAL` 指定同一 interop 测试程序，用实际安装的进程收发横竖两路节目。

```powershell
cargo test --locked -p orange-media-worker --test interop frozen_loop_pauses_inserts -- --ignored --nocapture
```

## 管理播出节点

在「团队工作台」打开房间，刷新排期并展开「播出节点与维护」，可查看每条线路已注册的节点、在线进程、当前场次、CPU 与显卡信息。管理员能让指定节点播完本团队现有场次并停止接新单。维护设置在执行进程重启后保留。共享工作站可以设置整机并发上限，多个团队同时开播也要共同遵守。达到上限时，桌面会显示名额已满，调度器可将排期交给同线路的其他可用节点。场次历史保留每次接管的稳定节点名和进程名。[节点部署与维护](packaging/windows/team-service.md)

2026-12-03 使用实际安装的 0.1.17，在一台 Windows 机器上配置三个逻辑节点标识。两团队争用整机唯一名额时，第二个团队的执行进程持续报告心跳，队列保持零次派发。启用它的备用节点后节目开播。随后终止第一团队的主执行进程，到接收端解出备用首帧用时 34.41 秒。另一房间的两路分别收到 1,035 和 1,110 个时间戳连续的视频包。新进程使用原节点名重新注册后，团队排空状态保留，备用场次继续播出。节点报告 18 个可用 CPU 线程及 Intel Arc Graphics。本次为单机短测，双物理节点 24 小时耐久另行验收。原始记录位于 `target/interop/schedule-1796239142-29172`。

节点调度回归使用 PostgreSQL 17 和独立的 FFmpeg 接收器。把 `ORANGE_TEST_PG_BIN` 和 `FFMPEG_BIN` 分别指向包含这些程序的目录，在有中文合成声音的 Windows 用户会话中运行以下命令。每次运行使用新的临时数据库，`node-fleet.json` 与实际收流文件保存在单独的试验目录。

```powershell
cargo build --locked --release -p orange-team-server -p orange-media-worker -p orange-avatar-worker
$env:ORANGE_TEST_TEAM_SERVER = (Resolve-Path target/release/orange-team-server.exe).Path
$env:ORANGE_TEST_SCHEDULE_EVIDENCE = (New-Item -ItemType Directory -Force target/interop).FullName
cargo test --locked -p orange-team-server --test tenancy -- --ignored --nocapture
```

## 将制作好的角色交给团队播出

在「角色排练」选好本机角色，再打开「团队工作台 → 团队角色库」。运营或管理员可以发布这个版本，为指定房间选择它，然后预约播出。排期保存所选内容的 SHA-256。节目播出期间可以为下一场换角色，备用执行端接管时仍读取原场次的版本。成员可以把团队草稿和对应角色一起取回本机，创建独立的排练房间。[团队角色库和部署步骤](packaging/windows/team-service.md)

2026-12-03 在 Windows 开发机从 0.1.15 MSI 升级到 0.1.16。两团队分别发布了同标识、同版本但内容不同的角色，跨团队下载被拒绝。将 PostgreSQL 备份还原到新库后，只读成员从原生工作台取回角色与草稿，本地 SQLite 房间重开后仍选中同一角色。恢复库中只读成员无法发布，运营成员可从本机目录发布新版本。

同一次安装验收使用两个独立缓存的本机播出进程。狐狸节目播出后，运营为下一场选择卡通鸭，随后终止原执行进程。35.44 秒后接收端解出备用狐狸画面。原节目和接管录像的横屏抽帧与狐狸参考图的每通道平均绝对误差均为 2.63，与鸭子参考图为 24.07（RGB 范围 0–255）。下一场使用损坏的鸭子缓存启动，执行端重新从数据库取回角色，竖屏录像对鸭子和狐狸参考图的误差分别为 1.57 和 16.33。两台物理机和真实平台长播另行验收。

复验时给下文的 PostgreSQL 测试同时设置 `FFMPEG_BIN`、`ORANGE_TEST_TEAM_SERVER`（与发布版媒体、角色进程同目录）和 `ORANGE_TEST_SCHEDULE_EVIDENCE`（证据父目录）。试验保存接管前后录像、观看确认及 `asset-versions.json`。本次证据目录为 `target/interop/schedule-1796238059-22020`，MSI 安装日志位于 `target/installer/msi-lifecycle-1796238033667`。

## 从 Blender 到桌面直播

在「角色排练」选择「榛果 · 四足狐狸」即可试播。点击「保存 Blender 制作包」取得可编辑的 `.blend`、实际导出的 GLB 和绑定清单，也可以用自己的 GLB 直接进入原生绑定面板。工作台列出导出文件中的骨骼路径、形态键、材质和动作；美术选好张口、眨眼、待机和问候控制，查看试播图后可另存或发布版本。团队执行端配置的内置角色 ID 为 `studio-fox`。[制作与复验说明](packaging/windows/blender-authoring.md) · [Blender 源工程](assets/characters/studio-fox/studio-fox.blend)

2026-12-03 使用实际安装的 0.1.15 导出制作包，由 Blender 5.2.2 LTS 重新打开并导出。重导出的 GLB 与包内文件 SHA-256 相同，含 21 个骨骼节点、10,224 个三角形和 7 个材质图元。横竖两种画幅各核对了中性、张口、眨眼、待机和问候五种姿态；重导出模型和发行模型的试播图在这十个样本中无超过阈值的像素差异。Blender 透明参考图与 Rust 中性帧经统一平移和等比缩放后的前景轮廓交并比为 0.9902。

原生绑定面板测试发布了这次重导出的模型，导出可移交角色包，再恢复房间的上次选角。随后由安装目录中的媒体与角色程序加载该角色包，使用本机 gemma4:26b、Windows 合成测试提问和听写完成两轮中文问答。两路横屏和一路竖屏各收到 1,444 个视频包、2,705 个音频包，打断后均恢复静音。两轮从输入结束到节目音频块为 2.95 秒和 2.58 秒。单画幅离屏 20 秒短测生成 500 帧，渲染 P95 为 14.55 ms；含模型和三路发送的运行窗口平均约 24.65 fps，最低窗口约 16.95 fps。以上为单机短测。0.1.14 升级、卸载、重装及旧房间保留均已验证。

## 加密推流与观看核验

RTMPS 默认使用系统信任库。使用企业接收器时可只给某个目的地添加 CA 公共证书，并核对指纹。本机中控和团队中控允许按发送连接登记观看端音画结果，附上本地证据文件的 SHA-256。接管和重连后会保留旧记录，新连接等待复核。[操作和诊断说明](packaging/windows/platforms.md)

本机 RTMPS 回归使用临时 CA、三个 TLS 终端和独立 FFmpeg 收流。测试播放实际中文合成语音，切换服务端证书以覆盖错误主机名、错误信任链、同一地址不同目的地的信任隔离和恢复后的关键帧。证书私钥位于临时测试目录。设置 `FFMPEG_BIN` 为包含 ffmpeg 与 ffprobe 的目录后，可运行：

```powershell
cargo build --release --locked -p orange-media-worker -p orange-avatar-worker
$env:ORANGE_TEST_PROGRAM_WORKER = (Resolve-Path target/release/orange-media-worker.exe).Path
$env:ORANGE_TEST_OPENSSL = 'C:\Program Files\Git\usr\bin\openssl.exe'
$env:ORANGE_TEST_NATIVE_EVIDENCE = (New-Item -ItemType Directory -Force target/interop).FullName
cargo test --locked -p orange-media-worker --test interop scoped_tls_rejects -- --ignored --nocapture
```

团队排期测试设置同一 `ORANGE_TEST_OPENSSL` 后，会为两个团队各配置一路 RTMPS 和一路 RTMP；核对故障前后的真实接收片段、观察记录、模型与用量。保留证据时，独立 TLS 测试生成 `result.json` 和 `diagnostics.jsonl`，团队测试生成 `viewer-checks.json` 与对应录像。

2026-12-03，在 Windows 开发机上用实际安装的 0.1.14 验证。错误主机名、错误证书链和未配置私有 CA 的连接均未传出 RTMP 应用数据。同一主机端口的其他目的地没有继承专用 CA。换回正确证书后 3.65 秒恢复发送，恢复视频首包为关键帧。健康加密路收到 604 个视频包和 1,130 个音频包，最大间隔分别为 40 ms 和 22 ms；重叠时段按源时间戳逐包核对了媒体负载。团队试验从终止执行进程到解出备用首帧为 34.93 秒。两个执行代次分别保留了原节目有声、备用节目静音的受控接收端记录，重新计算的录像 SHA-256 均与记录吻合。0.1.13 的安装升级、旧账单读取、卸载重装和房间数据保留通过。真实平台播放器、双物理节点与长播另行验收。

## 观众评论与推流平台

桌面中控提供 YouTube Live、Twitch、哔哩哔哩、抖音和自定义目标配置。YouTube 另有频道所有者 OAuth 只读采集器，可把观众问题送入团队场次的待选队列。运营选答沿用本场商品资料、模型额度和人工审核。采集器用分页游标恢复读取，处理重复、删除标记、禁言、限流和授权失效。安装包中附有各平台能力矩阵与授权步骤。[平台配置及 YouTube 授权指南](packaging/windows/platforms.md)

复验本机评论回路时，准备下文的 `ORANGE_TEST_PG_BIN`、`FFMPEG_BIN`，启动已有指定中文模型的本机 Ollama，然后运行以下 PowerShell 命令。测试采集器的 HTTP 对端使用合成事件，无需 Google 凭据。正式采集器固定使用 Google HTTPS 接口。

```powershell
cargo build --locked --release -p orange-team-server -p orange-media-worker -p orange-avatar-worker
$build = cargo test --locked -p orange-team-server -p orange-streaming --no-run --message-format=json | ForEach-Object { $_ | ConvertFrom-Json }
function TestBinary($name) {
    ($build | Where-Object { $_.reason -eq 'compiler-artifact' -and $_.target.name -eq $name -and $_.profile.test -and $_.executable } | Select-Object -Last 1).executable
}
$env:ORANGE_TEST_CHAT_COLLECTOR = TestBinary 'orange-team-server'
$env:ORANGE_TEST_DESKTOP_PANEL = TestBinary 'orange-streaming'
$env:ORANGE_TEST_TEAM_SERVER = (Resolve-Path target/release/orange-team-server.exe).Path
$env:ORANGE_TEST_TEAM_MODEL = 'gemma4:26b'
$env:ORANGE_TEST_SCHEDULE_EVIDENCE = (New-Item -ItemType Directory -Force target/interop).FullName
cargo test --locked -p orange-team-server --test tenancy -- --ignored --nocapture
```

2026-12-03 的开发机验收中，两次测试采集进程通过本机 HTTP 完成令牌刷新、限流等待、游标失效恢复及消息去重。4 条不同的文字经撤回、禁言处理后剩下 2 条待选；运营略过一条，通过原生控件选中试播杯问题。真实 PostgreSQL、本机 gemma4:26b、Windows 语音和独立 RTMP 接收端参与后续验证。角色依据房间材料回答“苹果”，批准前接收端静音，批准后播出编辑稿；跨团队、只读成员、旧执行代次的请求被拒绝。Google 同意屏幕、真实频道留言和平台播放器仍需用授权账号验证。

## 用量与账单

团队成员在「用量与账单」按开播月份和房间查询。节目时长按实际发出的不同视频帧计，各目的地独立累计；模型调用、媒体负载字节、重试和可取得的媒体进程 GPU 引擎读数分别列出。管理员可调整新排期的单价和模型额度，设置预算提醒或预算超限拒绝。整月 CSV 包含场次费用及执行代次、各目的地明细。旧版历史和失联缺失的尾段会标出观测范围。[口径、预算和操作说明](packaging/windows/team-service.md)

团队排期测试可额外设置 `ORANGE_TEST_TEAM_MODEL` 为本机 Ollama 中已安装的模型名。测试终止一个接收端再恢复，核对健康路包数，执行一次真实模型请求、重复提交、超额拒绝和人工批准，解码审核前后的音频，并在服务重启后重新导出同一份账单。设置 `ORANGE_TEST_SCHEDULE_EVIDENCE` 可保留 CSV、账单 JSON 与收流文件。

2026-12-02，使用实际安装的 0.1.12、PostgreSQL 17.12、本机 gemma4:26b 和独立 FFmpeg 接收端完成对账。健康目的地收到 778 帧；另一路经历一次重试，累计成功发送 695 帧。节目计 31.12 秒，各目的地合计 58.92 秒，重复提交的模型请求计一次。按测试单价（节目 3,600 分/小时、目的地 1,800 分/小时、模型 17 分/次）核得 78 分。已验证审核前静音、批准后有声，后改的费率未追溯生效，服务重启前后的 CSV 字节相同。强制中断的执行代次仅保留最后检查点，接管等待时段未计费。本次未取得可归属到媒体进程的 GPU 引擎读数，CSV 将其留空。开发机同时通过 0.1.11 旧排期迁移、升级、卸载和重装。

## 团队工作台

安装目录包含 `orange-team-server.exe` 和部署说明。在「团队工作台」用成员口令连接服务，可发布、读取、编辑团队草稿，将节目单取回本机排练。管理员可以授予或撤销席位，并为团队分配同时播出的场次数。为房间启动 `playout` 执行进程后，即可选择线路，立即开播或按本地时间预约。平台密钥在受信任的执行工作站配置。数据库冻结节目版本、检查同一目标的预约冲突，保留场次和各代执行记录。[部署和操作说明](packaging/windows/team-service.md)

0.1.10 的播出验收覆盖两个团队、两间房、相互争抢同一路线的独立执行进程，以及每房横竖两个回环 RTMP 接收端。测试在开播前修改草稿、重启控制服务，检查四个收流文件中的实际视频和中文语音；随后终止一个房间的活动执行进程，重新监听该房间的目标，测量首帧恢复耗时并核对健康房间的视频时间戳。要运行此项测试，在下方 PostgreSQL 测试环境中另设 `ORANGE_TEST_TEAM_SERVER` 为已构建的 release 服务可执行文件，`FFMPEG_BIN` 为 FFmpeg 与 FFprobe 的目录。可设置 `ORANGE_TEST_SCHEDULE_EVIDENCE` 保留收流文件和测量结果。该测试使用单台 Windows 主机，物理双节点和真实平台耐久仍待验收。

2026-12-02 使用实际安装的 0.1.10 完成上述演练。手动停播房间的两路各收 149 个视频包，定时结束房间的两路各收 391 个视频包，四路都解出了开场语音。另一次故障注入中，从终止执行进程到接收端解出备用首帧用时 32.32 秒；健康房间的两个观看端各有 980 个时间戳连续的视频包。已核验备用音轨静音、场次编号不变及执行代次由 1 变为 2。安装测试从 0.1.9 创建的数据库升级，验证了原成员口令、房间内容、卸载重装和工作台读取排期。

可用 PostgreSQL 17 的 `bin` 目录运行隔离测试。测试自行初始化独立临时数据库，启动真实服务，核对跨团队房间、事件、读写权限、并发修改和重启后的撤权。它使用操作系统临时目录与随机端口。Windows 可使用官方列出的二进制发行包。[PostgreSQL Windows 下载说明](https://www.postgresql.org/download/windows/) · [EDB 二进制及校验和](https://www.enterprisedb.com/download-postgresql-binaries)

```powershell
$env:ORANGE_TEST_PG_BIN = (Resolve-Path 'target/postgres-tests/pgsql/bin').Path
cargo test --locked -p orange-team-server --test tenancy -- --ignored --nocapture
```

2026-12-02 在 Windows 开发机验证了 0.1.8 到 0.1.9 的安装升级、卸载、重装及原房间开场词保留。使用 MSI 实际安装出的团队服务，在 PostgreSQL 17.12 的两个团队中验证了三种角色、跨团队房间与事件隔离、并发保存冲突、末位管理员保护和重启后撤权。将备份还原到新的数据库后，原生桌面面板测试通过真实 HTTP 读回了授权的中文草稿，已撤权口令仍无效。数据库和服务均位于本机。验收脚本可通过 `ORANGE_TEST_INSTALLED_TEAM_TRIAL` 和 `ORANGE_TEST_DESKTOP_PANEL` 指定这两个 Rust 测试程序，随 MSI 生命周期一起执行。

## 一场节目同时发横屏和竖屏

在“直播中控”选“当前角色”，为每个目的地选择“横屏 16:9”或“竖屏 9:16”。开播后可切换监看对应构图，在“场次记录”查看各目标当场使用的画幅。旧房间沿用横屏。OBS 或 Unity 提供的外部 RTMP 节目保留输入画幅。

在“节目单”勾选“画面显示播报字幕和商品段标题”。字幕按正在播报的语音片段和采样进度分页，商品段落左上角显示标题。两种画幅各自排字，左右预留至少 10%，字幕底部留出 13%。停播旧句、暂停节目或进入渲染备用画面时，对应字幕随节目撤下。字幕使用 Windows 已安装的中文字体；分页为片段内估算。

设置下文的 `FFMPEG_BIN` 和 `ORANGE_TEST_PROGRAM_WORKER` 后，可复验：

```powershell
cargo test --locked -p orange-media-worker --test interop landscape_and_portrait_keep_the_same_spoken_programme -- --ignored --nocapture
cargo test --locked -p orange-media-worker --test interop frozen_loop_pauses -- --ignored --nocapture
```

2026-12-02 的本机短测使用三路独立 RTMP 接收器。2D 鸭的两个横屏、一个竖屏各解出 385 个视频包和 719 个音频包。按节目时间对齐后，各路 AAC 负载散列一致，两路横屏 H.264 散列一致；竖屏分辨率实测为 720×1280。三路首次开口和首段语音落在同一 40 ms 帧窗口，打断后均恢复静音。独立的 3D 狐狸节目单短测中，横竖屏各收到 256 个视频包与 478 个音频包，收流画面像素验证了商品段字幕和标题在播报时出现、暂停后消失。两场运行期间按秒统计的渲染帧率均值分别约 25.05 和 25.02 fps。Windows 当前用户从 0.1.7 升级、卸载与重装 0.1.8 均已验证。正式容量、长播和平台观看端仍待实测。

## 节目单、资料和人工审核

在房间顶部打开“节目单”。可从示例开始，也可逐段添加开场、讲解、商品、互动或收尾，调整顺序，试听后保存。循环模式下，房间的独立开场词只播一次，之后循环节目单中的段落。只有配置了节目段落的房间才显示排程控制。0.1.6 房间默认保留原有开场词行为。

在直播中控可以暂停、恢复、跳过或定位到指定段落。暂停和“接续当前段”保留已编码的 PCM 采样位置。“进入下一段”会在人工语音接管时跳过已开始的段落。紧急打断会暂挂节目，按“恢复”或开始新的人工回合后可继续。可配置插播首次出声前的等待上限。重复的节目控制请求复用原确认，过期的位置版本会被拒绝。

在“商品与知识”中保存 CSV 模板，填写后导入。六列表头为 `编号,类型,名称,别名,事实,话术`。支持 UTF-8、带引号的逗号和多行字段；重复编号或无效行会使整批导入失败。导入的记录先进入待审核状态，审核后可将话术加入节目单。名称、别名和编号用于在当前房间挑选最多三条相关事实，简短追问可以沿用上一轮明确提到的商品。匹配到的编号显示在工作台中。是否答对仍应以实际资料和播出结果核对。

如果勾选“本场模型回答须人工确认后播出”，完整回答先到中控草稿区，运营人员可编辑后批准或丢弃。待审核阶段不会合成该草稿的语音，其他节目段落可继续播出。审批绑定场次与回合，过期草稿无法播出；此模式包含人工等待，不计入自动问答的首音频时延目标。

开播时冻结角色、台词顺序、循环与插播规则、回答审核模式和已审核资料。场次记录可以查看冻结内容并用其新建房间，创建的副本不包含旧平台凭据。脱敏诊断省略台词、资料正文、模型草稿和回答正文。

在已配置 `FFMPEG_BIN` 和 `ORANGE_TEST_PROGRAM_WORKER` 的本机测试环境，用 `cargo test -p orange-media-worker --test interop frozen_loop_pauses -- --ignored --nocapture` 验证节目单。0.1.7 的双路测试各收到 254 个连续视频包和 474 个音频包，解码音频证实暂停期间静音、插播有声，插播结束后从原讲解段第 19,200 个采样点接续。测试还核对了循环边界、跳段、重复控制请求、冻结版本和诊断脱敏。

在原生双路验证中设置 `ORANGE_TEST_GROUNDED=1`、`ORANGE_TEST_REVIEW=1` 和 `ORANGE_TEST_NATIVE_MODEL` 可测试资料匹配和人工审稿，建议使用文字测试输入。开发机上的 gemma4:26b 根据虚构商品的别名找到正确资料，连续回答了封签词和杯身颜色。两个接收端在等待审批窗口均解码出静音，批准后播出了编辑过的两段回答，另一条被拒绝的草稿没有进入播报。

## 直播间和场次

用顶部的“新建房间”创建独立草稿。房间名、开场词、角色版本、目的地和本机接流地址各自保存。升级前的示例房间沿用原有配置和端口。切换房间或关闭桌面窗口会清理本地排练输入，后台正在发送的节目继续运行。“总览”显示各房间当前场次、运行时长、发送路数及重试路数。

开播时锁定本场的标题、草稿版本、节目源、开场词和目的地。桌面发出的下播、插播和单路启停操作携带场次身份。一间房只允许一个活跃场次。受工作台管理的场次对相同的规范化服务器地址和完整推流码进行排他登记，另一个房间若使用相同目标会得到提示。

进入“场次记录”，点击某一场可查看开播配置、每个目标的主机、实际发送的媒体负载字节、发送时长、重试次数及最近 200 条事件。导出 JSONL 时读取完整的场次事件；输出文件省略开场词、回答正文、推流路径、密钥和认证令牌。观看端是否成功开播单列为待平台核验。

历史由持有本场操作系统文件锁的媒体进程写入 SQLite，桌面窗口可以断开再接管。若进程意外消失，打开总览、历史或开始新场次时会核对文件锁，释放失效的目的地占用，并以最后一次持久化心跳标记异常结束。数据目录为当前用户的 `%LOCALAPPDATA%\Orange Streaming`。

## 桌面排练

1. 安装 MSI，从开始菜单打开 Orange Streaming。编辑开场词后点击“播报开场词”。需在 Windows 中装有简体中文语音和可用的音频输出设备。
2. 在本机启动已有的 Ollama 服务并准备中文模型。点击“连接本机 Ollama”，选择模型，再输入问题并点击“发送并播报”。应用连接本机回环地址的 11434 端口，会列出本地模型；默认不访问远程推理服务。
3. 等角色说完后再追问，应用携带当前会话最近六个已完整播出的问答。点击“打断”取消正在生成或播报的回答，迟到事件会被丢弃。当前版本的会话记忆随窗口关闭而清空，房间草稿保存在磁盘。

## 中文按键说话

在排练的“角色对话”或原生直播的“直播问答”处选择输入设备。按住“按住说话”按钮或 F8 开始录音并打断上一轮，讲话时查看输入电平，松开后进行本机简体中文听写。每次最多 30 秒。切换工作视图、切换角色、窗口失焦或按 Esc 可取消当前语音输入，取消后丢弃迟到的转写。

已配置模型时，识别结果默认自动提交。勾选“先校对转写再发送”可在问题框中改正识别错误，再手动发送。尚未选择模型时也可先看转写。开播前可在排练页点击“预热所选模型”，提前加载本地 Ollama 模型。模型用量和保留时长以本地服务配置为准。

原生直播问答会按标点切分模型返回的文字。第一句可以先合成并播出，后续语音片段在后台准备，最多缓存两个待播片段。同一场内被打断的回答仅把已完整送入编码器的分句写入后续对话上下文。

采集使用 Windows WASAPI，系统语音识别引擎在应用进程内从 16 kHz 单声道内存音频进行听写。操作员的麦克风音频只用于识别，不写入节目音轨或录音文件。需要 Windows 中的简体中文桌面语音识别引擎、可用的输入设备和桌面应用麦克风权限。设备被拔出或无法识别时仍可打字提问。

### 0.1.5 识别与响应基线

2026-12-02 在开发机上用 10 个中文测试句分别合成清晰、低电平和 18 dB 信噪比样本。30 段音频均返回转写，识别耗时 P50 为 197 ms，P95 为 346 ms。清晰、低电平和加噪三组字面字符错误率依次为 11.8%、11.8%、27.6%。评测忽略标点与空格，中文数字转写成阿拉伯数字也计作文本差异。实机枚举到一个 48 kHz、双声道 F32 输入端点；本次测试没有录制环境声音。

下面的每行均为 gemma4:26b 预热后的 30 个独立回合。语音输入使用内存测试音频，计时从输入结束开始，包含重采样、识别、生成、合成及本机节目首个可闻 PCM 块送入编码器的时间。打断从控制请求确认测到首个被编码的静音块。测试使用正在播出的本机 RTMP 接收端。

| 推理配置 | 角色 | 输入 | 首音频 P50 / P95 | 打断 P95 |
|---|---|---|---|---|
| CPU | 2D 鸭子 | 语音 | 3.84 / 5.79 秒 | 47 ms |
| CPU | 2D 鸭子 | 文字 | 4.25 / 5.81 秒 | 54 ms |
| CPU | 3D 狐狸 | 语音 | 4.53 / 6.68 秒 | 77 ms |
| CPU | 3D 狐狸 | 文字 | 4.39 / 5.24 秒 | 79 ms |
| Intel Arc Vulkan | 3D 狐狸 | 语音 | 3.95 / 4.76 秒 | 71 ms |

本机配置通过 250 ms 打断门槛，3 秒首音频门槛仍待优化。模型预热、GPU 驱动、输出句长和目标机器都会影响结果。在 `FFMPEG_BIN`、`ORANGE_TEST_NATIVE_MODEL`、`ORANGE_TEST_PROGRAM_WORKER` 已配置时，设置 `ORANGE_TEST_VOICE_INPUT=1` 对语音链路运行以下测试；每次输出逐轮记录与分位数的证据目录。

```powershell
cargo test --locked -p orange-voice --test dictation -- --ignored --nocapture
cargo test --locked -p orange-media-worker --test interop measure_thirty_warm_turns_and_programme_interruptions -- --ignored --nocapture
```

## 角色资产

在“角色排练”中可选择卡通鸭、两种 3D 狐狸或 Seed-san 人形。点击“打招呼”可观察挥翅、摆尾、抬爪或点头。导入时可选择 `character.json`、GLB 或 VRM 1.0 模型，查看中性、开口和眨眼问候的试播图，再发布到本机角色库。GLB 可在原生窗口配置绑定，VRM 导入支持半身或全身构图。旧版仍保留，上次的房间选择可一键恢复。播出中的场次继续使用开播时冻结的摘要。

2D 图层使用等尺寸透明 PNG，清单按顺序叠加。GLB 支持内嵌纹理、四权重蒙皮、关节旋转、位置形态键，以及 STEP、LINEAR、CUBICSPLINE 的位移、旋转与缩放动作。VRM 根据人形骨骼编号和预设表情自动绑定，已验证元音形变、眨眼、旋转复制约束、半透明基础色材质和画面署名。模型使用条件、兼容边界及 Live2D 和照片级真人接入评估随 MSI 一并交付。[角色格式说明](packaging/windows/character-formats.md)

内置人形使用 VirtualCast, Inc. 创作的 **Seed-san**，保留上游模型原件和 VRM Public License 1.0 元数据，画面中可见作者署名。[上游样例及署名](https://github.com/vrm-c/vrm-specification/tree/94e82dd346fa6cf0337c4421728640e5252dd38e/samples/Seed-san) · [项目内素材](assets/characters)

美术制作时，可在 Blender 中把纹理、蒙皮和动作一起导出为 glTF Binary，再在工作台设置映射。早期“赤栗”样例由 Rust 工具生成；“榛果”的原始网格、权重及动作来自 Rust 造型工具，播出文件由原生 Blender 工程导出。以下命令可直接检查或渲染已发布的样片：

```powershell
cargo xtask avatar check assets/characters/copper-fox
cargo xtask avatar render assets/characters/copper-fox 80 target/fox-preview.png
cargo run --release --locked -p xtask -- avatar bench assets/characters/copper-fox 600
cargo xtask avatar check assets/characters/seed-san/Seed-san.vrm
cargo xtask avatar render assets/characters/seed-san/Seed-san.vrm 80 target/seed-preview.png
```

VRM 1.0 验收使用原生桌面导入检查、运行中的素材版本和独立 FFmpeg 接收器。复验时先设置下文的 `FFMPEG_BIN`、`ORANGE_TEST_PROGRAM_WORKER` 并启动装有指定模型的本机 Ollama。在 Windows 安装中文语音和听写组件后运行：

```powershell
$env:ORANGE_TEST_VRM_FILE = (Resolve-Path assets/characters/seed-san/Seed-san.vrm).Path
$env:ORANGE_TEST_NATIVE_MODEL = 'gemma4:26b'
$env:ORANGE_TEST_VOICE_INPUT = '1'
$env:ORANGE_TEST_PREWARM = '1'
$env:ORANGE_TEST_NATIVE_EVIDENCE = (Resolve-Path target/interop).Path
cargo test --locked -p orange-media-worker --test interop landscape_and_portrait_keep_the_same_spoken_programme -- --ignored --nocapture
```

测试把两句合成的中文问题交给 Windows 语音识别，让第二句追问第一句提供的偏好。在横竖收流文件中检查回答有声、口型起始，以及打断后的静音。测试还会在播出期间发布同一模型的全身版本，终止该场渲染子进程，再对照两个版本的真实渲染帧核对恢复画面。开发机的 720p/25 fps 离屏短测中，复用静态几何的颜色与深度后，375 帧全部生成，渲染耗时 P50 为 5.1 ms、P95 为 7.1 ms。端到端问答时延和长播容量另行测量。

2026-12-02 使用实际安装的 0.1.11、本地 gemma4:26b 和三个独立回环 RTMP 接收端运行该测试。角色在第二轮正确复述了第一轮的“苹果”。两路横屏及一路竖屏各收到 1,175 个视频包和 2,201 个音频包，首次明显张口与语音落在同一个 40 ms 视频帧窗口，打断后的尾段均为静音。两轮从语音输入结束至节目音频块分别为 3.00 秒、2.51 秒，仅为这次短测。直播中发布全身版本后，重启的渲染器仍输出本场冻结的半身构图。开发机还验证了 0.1.10 升级、卸载重装和旧房间数据保留。

独立渲染器 `orange-avatar-worker.exe` 从标准输入接收 JSON 会话描述及逐帧控制。每帧在标准输出返回一个 8 字节小端 48 kHz 时间戳，后接按协商画幅顺序排列的 RGBA8。桌面排练预览使用 640×360，直播按各个输出画幅分别渲染。当前离屏实现为 CPU 深度缓冲光栅化和 2D 图层缓存。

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
cargo test --locked -p orange-streaming system_playback_advances_mouth_and_accepts_interrupt -- --ignored --nocapture
```

在工作台编辑房间名或开场词时，程序自动保存到当前用户的 `%LOCALAPPDATA%\Orange Streaming\studio.sqlite3`。点击“播放嘴型样本”可观察同一份回放的口型，点击“打断”立即回到待机。样本时钟为 48 kHz，内含一次取消和一次迟到的旧回合指令。

## Windows 测试安装包

构建机使用 WiX 4.0.6 和 .NET SDK。以下命令生成当前用户范围的测试 MSI：

```powershell
dotnet tool install --tool-path .\target\packaging-tools wix --version 4.0.6 --allow-roll-forward
cargo xtask package-windows
```

打包命令使用同一 Cargo 工作区生成的桌面端、角色进程、媒体进程和团队服务，输出 `target/installer/OrangeStreaming-<版本>-x64.msi` 及同名 SHA-256 校验文件。安装程序注册开始菜单入口，程序文件位于当前用户的 Programs 目录。项目数据库独立于安装目录，卸载程序保留房间草稿。

0.1.5 已在开发机完成真实的当前用户 MSI 安装验收：从 0.1.4 升级，核对三个程序的安装文件哈希，卸载、重装并再次启动，在隔离用户资料中保留了自定义中文开场词。该测试覆盖含中文和空格的自定义程序目录，卸载后核验了注册状态、开始菜单项和程序文件。干净 Windows 镜像上的发布验收另行进行。

下列测试会实际修改当前用户的安装注册与开始菜单，仅在专用测试会话使用。它要求显式设置 `ORANGE_TEST_PER_USER_INSTALL=1`，并将 `ORANGE_TEST_MSI_PREVIOUS`、`ORANGE_TEST_MSI_CURRENT` 指向带配套校验和的相邻版本安装包。发现既有安装或快捷方式时会退出。

```powershell
cargo test --locked -p xtask --test windows_msi -- --ignored --nocapture
```

## 角色直播

1. 在“角色排练”选好角色，编辑开场词。打开“直播中控”，选择“当前角色”，填写获授权的目的地服务器和推流码，然后点击“开始角色直播”。至少一路开始发送后，后台会合成开场词并播出。
2. 中控显示实际节目编码前的缩略画面、节目时长及逐路状态。可输入插播词或打断当前回答；直播问答框可指定本机已有的 Ollama 模型。已完整送入节目编码的最近六轮问答供下一轮参考。模型、声音与推流都由后台任务执行，关闭工作台窗口后继续工作；重新打开中控可以查看并结束原场次。
3. 本机媒体进程按 48 kHz 音频时钟向角色进程请求同一姿态的各个构图。每个画幅编码一次 25 fps H.264 Baseline（1280×720 或 720×1280），所有目标共用一条 48 kHz 单声道 AAC 音轨。渲染器断开时停止当前语音、切换备用画面和静音，并尝试重启渲染器。本机中控可按需开启节目监听，远端团队缩略预览保持静音。

编码通过 Rust 调用 Windows Media Foundation 同步 H.264 和 AAC 系统组件。系统需具备相应媒体功能，安装包携带自研工作进程，中文语音使用系统已安装的声音。测试时 FFmpeg 作为独立收流与解码工具。[微软 H.264 编码器说明](https://learn.microsoft.com/en-us/windows/win32/medfound/h-264-video-encoder) · [微软 AAC 编码器说明](https://learn.microsoft.com/en-us/windows/win32/medfound/aac-encoder)

## 外部节目转推

1. 在“直播中控”选择“外部节目”，填写一至两个目的地。服务器栏填平台的 RTMP/RTMPS 服务器和应用路径，推流码栏填该路的完整流名及平台附加参数。点击“启动接收与转推”。目标设置和接管凭据使用当前 Windows 用户的 DPAPI 保护后保存在本机。
2. 在同一台机器的 OBS 中选自定义服务器，复制工作台显示的输入地址和输入推流码，使用 H.264 视频与 AAC 音频开始推流。工作进程复用输入的编码包，并独立为每个目标连接、发送和重试。目标重连后从新的关键帧重新开始。
3. 工作台显示每路的连接阶段和本次连接发送的媒体字节。可以单独停推或恢复，也可关闭工作台窗口再重开接管。“停止本场转推”关闭本机媒体工作进程。观看端是否已经开播仍需平台侧核验。

示例房间的本机 RTMP 入口使用 19350 端口，受令牌保护的控制端口为 19351。其他房间首次进入直播中控时分配并保存独立端口对，均只监听回环接口。按标准系统证书校验远端 RTMPS 证书。FFmpeg 仅用于开发测试，安装包内的媒体工作进程由 Rust 实现。

### 独立收流验证

给 `FFMPEG_BIN` 环境变量设置含 `ffmpeg.exe` 和 `ffprobe.exe` 的测试工具目录，然后执行：

```powershell
cargo test --locked -p orange-media-worker --test interop healthy_destination -- --ignored --nocapture
```

测试创建动态端口，实时发送 25 fps H.264 和 48 kHz AAC；中断一路接收端 60 秒，再恢复、单独停推和重新启用。它独立解码各次收流文件并与连续健康路的视频、音频包时间戳及内容哈希核对。日志与录像的位置在测试输出中显示。

设置 `ORANGE_TEST_PROGRAM_WORKER` 为发布版媒体进程的完整路径后，运行以下命令验证单机双房间。测试同时开播 2D 与 3D 两间房、四路回环输出，尝试抢占目的地、发送过期或错误凭据的控制命令，再强制结束测试自己的单个媒体进程并重新开播。最后检查两个房间的独立历史、完整解码及健康房间的视频时间戳。

```powershell
cargo test --locked -p orange-media-worker --test interop two_rooms_keep_independent_histories -- --ignored --nocapture
```

2026-12-02 的 0.1.6 开发机验证取得六份可解码收流文件（四路初始输出、两路恢复输出）。强制结束 A 房媒体进程后，B 房的 160 个视频包时间戳连续；A 房旧场次被标记为异常结束，重新开播后拒绝了针对旧场次的下播命令。另已验证 DPAPI 房间凭据隔离和从 0.1.5 升级、卸载、重装时的房间数据保留。这是单机短时测试，跨团队与跨节点耐久另行验收。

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
