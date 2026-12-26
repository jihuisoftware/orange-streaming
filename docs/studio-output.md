# 独立场景窗口的录制与推流

## 工作台布局

在独立场景制作顶栏点击「录制与推流」。桌面窗口通常会在右边展开设置，拖动分隔线可调整宽度。编辑区和右栏分别滚动。左边「场景预览」显示可编辑的草稿。使用本机场景输出后，右边「节目监看」显示媒体进程返回的画面。切场按钮在节目监看下方，切换前请核对预览和将要切入的场景名。外部 RTMP 模式只转发上游原始节目。

编辑区域变窄时，打开「+ 添加图层」选择素材、摄像头、窗口或角色。此时图层属性在预览下方，点「转到图层属性」或「返回画布」可在两处跳转。收起输出栏能给构图留出更多空间。调音台和虚拟主持设置可拖动、调整大小。关闭调音台不会断开已选择的声音来源，需要停用时请点「断开预览音频」。

有播出或录像时，顶栏会显示当前状态。录像计时按已写入的时长显示。发送路数按最近 3 秒有进度的目标统计，分母只含已启用的目标，停用的另列。媒体进程状态超时时不显示旧的发送数字。收起右栏不会停止输出，点「结束本场」后在顶栏确认或选择「继续播出」。请在平台播放器分别核验真实观看效果。

## 外部 RTMP 接流

选择「录制与推流 → 外部 RTMP 转推」，指定录像目录或一个以上目标。检查通过并确认启动后，界面显示本机回环地址和复制本场接流码的按钮。上游编码器和工作台需要在同一台电脑运行。接流码仅用于本次会话，与场次编号、管理口令和平台推流码分开。复制后请留意剪贴板中的敏感内容。

在上游启用 H.264 和 AAC。接入成功后核对收到的音视频包、关键帧以及各目标的发送情况。接收器只允许一个上游同时发布。上游断开会结束当前文件分段并断开目标，工作台继续监听。用本场地址和接流码重接后，新分段和转推从可用的关键帧开始。新目标可能错过上游开头的一个关键帧间隔。选择后台继续时仍使用原接流地址和本场接流码。结束本场后需重新获取。

外部输入不启用本机场景、调音台、角色、编码器、F6 遮挡和画幅切换。画面、声音与切换在上游处理。编辑器里的画面仍是草稿，接收数据和目标状态不能代替到平台观看端检查。默认的「本机场景」模式可直接开播，不需要外部编码器。

## 从本机录像开始

1. Windows 在工作台顶栏打开「独立场景制作」，再点击「录制与推流」。也可直接运行 `orange-streaming.exe --scene-studio --output`。Mac 开发包直接进入场景制作，仍需原生验收。
2. 第一次可选「全屏测试」场景。需要校准声音时勾选同步提示音。普通场景不需要角色、AI、OBS 或外部服务。若选用了虚拟形象，请先匹配场景引用的角色版本。
3. 选择分辨率、帧率和目标码率。需要硬件编码时，在 Windows 点击「读取编码器」，选择带「硬件 · 」前缀的设备。按实际横竖屏组合试编码，失败时可手动选回系统默认。选择录像目录后，设定画幅、MP4 或 FLV 及分段长度。默认按 30 分钟分段，预留 128 MiB，不自动删除旧段。没有推流目标时只写本地录像。
4. 在调音台核对推流和录制两列，停止试听和十秒试录，断开模拟测试音。确认是否需要麦克风与系统声音。连接的显示器和系统声音可能包含通知、其他软件或通话，请只选已获许可的来源。
5. 点击「检查本场设置」。预检会核对素材、角色、设备、录像目录和编码器，不连接推流平台。更改场景、设备、画面或输出设置后需要重新检查。通过后再点「确认开始本地录像」。启动时会对确认时的配置再次检查。
6. 「暂停录像」会结束当前段，点击「继续录像」后由关键帧另起新段。点击「结束本场」并确认，等待录像收尾后检查最近文件。独立窗口不接管原有房间的后台会话。

开播前可以从已保存场景选取[自定义静音备用](../packaging/windows/studio.md#自定义静音备用场景)。开播前更换备用后需要重新检查。已进入遮挡后，可以[更换正在播出的备用画面](../packaging/windows/studio.md#遮挡期间更换备用画面)，主节目保持静音遮挡。在受保护的来源中断后，先重选来源或在备用期间切到可用场景，再确认恢复。

### 已配置平台时仅录像排练

进入「录制与推流」。配置过目标时，点「仅录不推，保留目标」，再选择录像目录、画幅和格式。检查本场设置，核对「0 路推流」，再点「确认仅录像排练」。外部 RTMP 节目点「确认本机接流并仅录像」，由上游连接本场的本机地址。没有添加目标时，直接选择录像目录即可。

排练按实际场景、录像混音和设备设置执行，可练习切场、字幕和角色插播。未使用的推流地址和密钥不会交给检查程序或媒体进程。已选择的设备、声音及可选的模型服务仍会按设置运行。只想用合成信号检查电脑时，请改用「本机试录 10 秒」。

点「结束本场」并确认，在「场次与录像」回放 MP4。推流目标不会自动恢复。点「恢复推流设置」后仍需重新检查本场设置并确认。请核对推流混音，必要时再次启用虚拟主持。切换模式会清除旧检查结果和自动删除分段的选择。目标暂存仅在当前窗口和房间有效，关闭窗口（包括后台继续）或切换房间后需重填。

## 磁盘空间与保留

开播前选定录像目录，展开「磁盘空间与保留」。独立窗口默认预留 128 MiB，可设 32–1048576 MiB。预留是停止阈值，不会提前占用磁盘。当前目录或设置发生变化需重新检查。剩余空间低于阈值时录像停止，健康推流继续。

默认保留全部分段。在 Windows 可主动勾选「本次录制只保留最近的完整分段」，按需选择 1–100 段，初始为 5 段。**超出上限的旧完整分段会永久删除，不进回收站。** 当前写入中的文件不计入完整段数。启动前的检查与确认均使用本场配置。启动后清除下一次录制的滚动保留选择。在播出中另开录像或重新选择目录时仍按默认规则保留所有分段。Mac 开发版不提供自动删除选项。

如果切段时报告写入或收尾失败，请在「场次与录像」检查故障时间前后的两个分段。上一段可能仍在接收音频，此时下一段已开始写画面。软件会尝试分别收尾，停止本次录像的自动删除。对未完成段请另存恢复副本，保留原件。尚未收到音频的短片段可能只有画面，无法在工作台回放。

## 同时发送多个画幅

每次点击「添加推流目标」新增一个目的地，最多 16 个。可分开填写服务器和推流码，也可用遮罩输入框[拆分完整 RTMP 或 RTMPS 地址](../packaging/windows/platforms.md#目的地配置)。各路可独立选择横屏或竖屏。窗口内的推流码不保存到草稿，也不随场景导出。重新开播时需重新填写。

- 推流使用与本地录像相同的节目时钟。相同画幅共享视频编码，录像和推流的混音可分离。若同时启用两者，确认按钮会明确提示「确认开始录像与推流」。
- 在「录制与推流」中核对每路的发送状态、帧率、码率、漏帧、滞后包和重试次数。超过 3 秒未收到发送进度时，不显示上一次的速率。可停用某一路并重新连接。连接状态只反映媒体进程，需另在平台观看端核验。
- 「节目监看」默认只显示当前节目画面，可选本场已启用的画幅，也可[开启节目监听](sound-desk.md#独立工作台节目监听)。它来自媒体进程，和未切入的场景草稿分开。切场、遮挡或切换方向后，先等待匹配的新画面。关闭输出面板会停止请求节目缩略图，录像和网络发送继续。显示的共享数量只统计预览与播出都能取得画面且实例相同的来源。
- [推流中更换录像目录](#推流中更换录像目录)时，停录和重新开录都需要确认。推流目标继续运行。
- 预览中修改场景后，选择直接切换、交叉淡化、淡出到黑场或双向擦除，再点「切到预览」或按 F9。转场时长默认 600 毫秒，范围 120–2,000 毫秒，步长 40 毫秒。F9 要求工作台有焦点，输出面板展开，场景就绪，未打开场次窗口、编辑文字或拖动控件。切入角色层时需要开场已预载相同形象。
- 急需遮挡时点击「紧急遮挡并静音」或按 F6。工作台有焦点时，收起输出面板仍可按 F6 请求遮挡，重复按键不会取消遮挡。确认来源和声音后点「退出静音备用…」并再次确认。大素材的切场准备不占用操作员的控制请求线程。
- 预览调整不会自动改动在播的场景和声音。「应用调音台参数」只调整原有音轨。更换麦克风或系统声音时，在调音台选择预览设备，再展开[切换播出音频设备](sound-desk.md#播出中切换输入)确认接入。停止预览不等于停止播出，使用「断开播出音频输入」可解除本次输出的设备输入。
- 点「结束本场并退出」会停止此独立窗口的全部输出。尚未授权后台继续时，若工作台异常退出，媒体进程发现控制管道关闭会尝试停止并完成本地文件。原 Windows 直播房间的后台运行方式保持不变。

### 推流中更换录像目录

1. 如果正在录像，点「停止录像，继续推流」，再点「确认停止录像」。点「取消停录」可继续原录像。因空间不足已停录时，可直接进行下一步。
2. 点「选择目录并设置录像…」。如果旧目录仍在收尾，请另选其他目录。磁盘空间不足时请换到有足够空间的卷。普通节目可选本场已启用的画幅，外部转推保留上游原画。选择 MP4 或 FLV、分段时长与预留空间。本次设置默认关闭自动删除。
3. 点「检查录像目录」。工作台会读取剩余空间，写入、同步并清理临时文件。试写通过后，在 30 秒内点「确认开始录像」，从下一关键帧开始新录像。Windows 上若开启限量保留，需点「确认录制并自动删除超额分段」。修改设置或超时后请重新检查。

停录到新录像开始之间的画面不会补录。确认状态变为「录像中」且时长增加后，再到场次记录中核对各段文件。

### 预载下一场景

在独立工作台使用本机场景开播后，先编辑下一场景。在「节目监看」下方点「预载预览素材」。媒体进程会提前载入两种画幅的图文、音视频首帧及当前场次已配置的角色。原节目继续，预载本身不会切场，也不会打开新的采集设备。预览中已选设备仍按原设置采集。

- 显示「素材已预载」后，核对预览，选择转场，再点「切到预览」或按 F9。采集设备要在切入时重新检查，角色渲染器也需要可用的新画面。切入前检查失败时保留原节目。
- 每个独立房间一次只能预载一个场景。预载完成后最多保留 60 秒。更换预览、改变图层或重新绑定设备后，F9 不能把原先预载的内容切入。可回到完全相同的预览，或点「取消预载」再重新准备。
- 备用状态变化、切入其他场景、转入后台或超时都会使预载失效。出现失效提示时请取消后重试。需要立即遮挡时仍可按 F6。外部 RTMP 由上游切场。

未选择预载时也可直接切场。预载涉及额外的解码器和内存，结束或取消后会释放未使用的资源。选择预载后仍可以更改转场类型和时长。预载的本地媒体不会从等待时间开始播放。转场共用的循环文件沿用原有的连续播放规则。

按下方「受控复验」准备独立临时目录、发布版媒体和角色进程及 FFmpeg。以下用例分别检查真实素材切入时刻、失效保护与一分钟自动释放。第一项会逐帧检查测试色条、静音备用及新场景出现的节目时刻。第二项需约 65 秒。

```powershell
cargo test -p orange-streaming production::tests::preload:: -- --ignored --nocapture --test-threads=1
```

## 后台继续和接回

1. 确认有权在窗口关闭后继续使用所有在播来源。关闭独立窗口，在提示中勾选「我确认关闭窗口后继续采集和输出」，再点「后台继续并关闭窗口」。也可点「返回编辑」放弃。切场或媒体进程尚未就绪时，等状态稳定再操作。
2. 等待授权成功后窗口自行退出。已启用的摄像头、窗口、显示器、麦克风和系统声音仍可能被采集。当前场景、节目单、静音备用状态、外部接流、录像和推流由原进程继续执行。原有的分段清理策略继续生效。桌面监听和评论连接会断开。
3. 在同一台电脑用原系统用户打开同一个独立房间。也可在其他房间的「房间管理」点「接回后台」。工作台核对房间、场次和媒体进程后重新连接，显示原节目的监看与控制。编辑区仍然是保存的草稿。重新选择预览来源和角色后再切入，评论服务需重新授权。原窗口未关闭时，请使用原窗口操作。
4. 已选择后台继续的场次，接回后控制窗口异常退出也可能保持输出。连接失败时检查「场次与录像」，使用「重新检查并连接后台」。请勿重复开播。点「结束本场」并确认，等待录像收尾并核对平台。注销、重启、休眠、进程被终止或断电均可能中断输出。此功能不会在系统重启后自动开播。

后台连接所需的本机回环地址、场次身份和控制凭据只存放在该用户的临时连接文件中。Windows 使用当前用户的 DPAPI，macOS 代码要求仅文件所有者可访问。文件中没有平台密钥、接流码或采集配置。正常下播会移除连接文件，清点异常结束的场次时也会清理。不要复制或改动正在使用的资料目录。升级、备份和还原前请结束全部输出。

### 草稿无法打开时管理后台播出

从 Windows 开始菜单或工作台的「资料管理」进入「管理后台播出」。也可在独立房间打开失败时点「打开资料管理」。Mac 开发版可用 `--profile-manager` 打开同一界面。

- 核对房间编号和场次前八位。这里仅管理当前系统用户已授权转入后台的独立场次，也包括已接回的场次。列表显示本机发送进度、录像和采集类型。未转入后台的窗口、旧房间与团队节点仍由各自中控管理。请同时检查平台播放。
- 本机场景可单击「紧急遮挡并静音」。工作台等媒体进程确认应用备用画面才提示成功。遮挡时仍然采集和输出。此页不能解除遮挡。恢复前回到原工作台核对主场景。外部 RTMP 的遮挡与静音由上游控制。
- 点「结束本场…」后再次确认。Esc 或「取消下播」放弃本次操作。下播请求只针对所选场次，其他房间和独立预览继续工作。下播后会检查场次锁是否释放以及结束原因。无法核实正常收尾时请检查最后一段录像。
- 本页从本机临时连接文件查找仍持有场次锁的媒体进程，无需读取草稿、房间清单或加载角色。查看不会接回、开播或获取外部接流码。管理页关闭时节目继续。连接文件丢失、权限或进程异常会导致场次不可见或操作失败，空列表不能作为已下播的证明。请核对原工作台和平台。

### 复验后台交接

先按下方复验步骤准备发布版媒体进程和 FFmpeg。将 `ORANGE_OUTPUT_TEST_HOME` 设为全新空目录。以下测试只使用测试画面、合成音和本机回环。

```powershell
cargo test -p orange-streaming production::tests::background::background_continues_and_rejoins -- --exact --ignored --nocapture
```

测试会启动单独的工作台控制进程，模拟点击退出、取消和授权按钮，等待控制进程退出后接回两次。核对原会话、RTMP 连接和录像编号、节目监看、逐包时间戳、脱敏诊断及临时连接文件的清理。

下列两项均需新建独立的 `ORANGE_OUTPUT_TEST_HOME`。第一项在两个房间四路回环发送期间损坏第一间的测试草稿，验证管理页取消下播、紧急遮挡、静音和最终下播，并独立解码两份录像和四路收流。第二项验证外部转推在重新接回后可由管理页结束，原控制窗口能识别正常收尾。

```powershell
$env:ORANGE_OUTPUT_TEST_HOME = (New-Item -ItemType Directory -Path ("target/interop/rescue-" + [guid]::NewGuid().ToString("N"))).FullName
cargo test -p orange-streaming production::tests::rooms::emergency_cover_and_stop_without_opening_the_damaged_draft -- --exact --ignored --nocapture
$env:ORANGE_OUTPUT_TEST_HOME = (New-Item -ItemType Directory -Path ("target/interop/rescue-rtmp-" + [guid]::NewGuid().ToString("N"))).FullName
cargo test -p orange-streaming production::tests::passthrough::external_relay_recognizes_emergency_shutdown -- --exact --ignored --nocapture
```

## 确认各路服务器和证书

完整地址拆分前不会替换已填写的目标。若输入错误，可点「取消填写」保留旧值，或选择「仅录不推，保留目标」先做本机排练。确认推流前核对每个目标的主机、端口、平台和画幅。外部接流按上游原画输出。

使用自建 RTMPS 服务时，可在该目标的「TLS 信任设置」中选择一个 PEM 或 DER 格式的 CA 公共证书。核对证书指纹后再开播。变更主机或端口时需要重新选择证书或点「恢复系统信任」。每路独立设置，独立窗口关闭后需重新填写。检查本场设置不会连接服务，开播后还需到实际播放器核验。

## 估算上行和录像空间

选择目标和录像目录，点「检查本场设置」。在「流量与录像估算」输入计划时长，可选填可用上行。时长默认 60 分钟，可调到 1–1,440 分钟，上行为 0 时不作比较。这些数字仅供当前窗口估算，不改变码率、发送目标、录制保留规则或节目结束时间。未执行网络测速或试推。

例如，视频目标 2,500 kbps 加上 AAC 96 kbps，两路非回环推流合计 5,192 kbps。按 4 小时估算，网络媒体数据约 8.70 GiB，另录制一份约 4.35 GiB。两个目标共用同一画幅和编码器时，也要发送两份数据。画面静止时实际码率可能明显偏低。请为码率波动、协议、文件封装和其他应用留出余量。

- 仅录像排练不计暂存的发送目标。本机明确的回环地址及 `localhost` 计入推流份数，扣除后显示预计网络上行。检查期间不解析域名，局域网目标或其他主机别名保守地计入网络。网络上行包括可能只经过局域网的流量。
- 外部节目没有本机目标码率。可填上游编码器的音视频合计码率，留 0 时不估算。普通场景使用本场视频和音频目标码率，静音仍保留音轨。
- 录像使用检查时扣除磁盘预留后的可用空间。保留所有分段时按整场算，滚动保留时按计划时长和「保留段数加正在写入的一段」对应时长中的较短值算。关键帧延迟或旧段清理失败可能使实际占用更大。提示不足时可调整输出或更换目录后再检查。
- 直播时，输出详情汇总每条线路最近一次报告的媒体速率。停用的目标不计入分母。正在重连、超过 3 秒没有新发送进度或尚未报告速率的目标不会沿用旧值。只收到部分读数时显示「推流小计」和已计入的路数。此处不包含网络协议开销，不能用于推断剩余带宽。

## 推流连接与恢复

如果一路提示「断线重试」或「正在重连」，先看错误原因。恢复网络或接收器后，可等待倒计时结束，也可点击该路的「立即重试」。不用停止其他路、录像或当前节目。

- 首次失败后等待 1 秒。连续未能发出媒体时，下一次等待 2 秒，此后每次等待 4 秒。重新发出媒体或手动停用后，下一次失败从 1 秒开始。倒计时只计算再次连接前的等待时间，后续握手、等待关键帧和播放器缓冲另计。
- 「立即重试」只跳过当前一次等待。网络、账号和密钥问题仍需在相应平台处理。等待已结束时，旧点击不会断开新连接。主动停用后请使用「重新连接」或「恢复推流」。如果外部节目断开，请先恢复上游输入。
- 发送恢复后，在平台播放器检查画面和声音。即使先前核验过，连接编号变化后也须重新登记。自动重试和手动重试使用同一套证书校验。

每个目标独立连接、重试和等待关键帧。输出面板中的往返时间来自 RTMP 控制消息，建立连接时间包含 TCP、适用的 TLS 握手及 RTMP 发布协商。等待关键帧从接受发布到取得本次连接首个可用的视频关键帧计算。这些读数不能证明观众已经收到画面。

- 对端曾正确回复探测后，若连续至少 8 秒既未收到有效探测回复，也未收到前进的数据确认，工作台会在下一次检查时仅重连这一路。尚未确认支持探测的接收端最多探测四次，不会仅因未回复而反复重连。此类接收端的故障仍依赖读写错误、超时或队列积压发现。
- 若读到的待发包已经积压超过 1.5 秒，放弃此连接中的过期队列，再从新关键帧开始，避免加速补发旧画面。相同画幅共用视频编码器。新连接发出的关键帧请求会合并，编码器不接受时等待下一个常规关键帧。外部 RTMP 直转仍由上游提供关键帧。
- 可在「场次与录像」查看断线原因、重试次数和恢复时最后一次连接及等待关键帧的耗时。手动停推、节目源结束和未确认恢复分别记录。恢复时间按本机再次发送媒体数据计算，真实观看情况请在平台播放器核验。

### 重连后核对观看结果

独立工作台最多可配置 16 个目标。开播前逐路核对平台、服务器和画幅。开始发送后，如果平台后台仍在预览，请先按提示确认开播。实际可同时发送的路数受上行带宽、设备和平台授权限制。

工具栏分别显示发送进度和平台人工核验结果。打开「录制与推流」，点「平台核验」下的目标编号可直接定位到该路详情。目标按数字顺序排列，点击编号不会停推或保存观察。

- 「待核验」表示当前连接有发送进度，但尚未登记平台播放结果。只在受控端收到节目也属于待核验。
- 「音画正常」表示最新一次人工登记同时看到了画面、听到了声音。缺少任一项就列入「音画异常」。有意静音也会显示无声音，请结合场景判断。单次人工登记不能证明当前仍在播放。
- 「等待发送」和「已停用」不参与平台核验统计。如果本机超过 3 秒没有新的发送进度，即使连接还在，也会暂时隐藏这路结果并停止接受新记录。恢复发送后，同一连接可继续核验。连接编号变更时要重新检查。历史中的旧记录仍会保留。

1. 在每个实际的平台播放器检查画面和声音。在对应目标下点「记录实际观看结果」，选择「平台观看端」，分别记录画面和声音。使用本机收流器时请选择「受控接收端」。同一连接可多次登记。
2. 重新启用目标或发送端自动重连后，核对连接编号。新连接需要重新检查，旧连接的结果只保留在历史中。连接编号在单场内分配，可能不连续。
3. 在「场次与录像」找到对应目标，展开「逐次连接核对观看结果」。上方按每次连接的最新平台观察统计。没有登记平台结果的连接显示待核验，即使受控接收端已确认。下方分别列出平台和受控接收端的观察时间、画面和声音。单次观察不能证明整个播出时段的观看质量。

在 Windows 免安装版中可用以下命令复验停流与恢复。测试启动三个隔离的本机媒体进程，保持转推连接，暂时停止送入数据，检查新的受控接收端观察被拒绝、恢复后可以登记、平台仍待核验。无需账号或采集设备。

```powershell
$env:ORANGE_TEST_PROGRAM_WORKER = (Resolve-Path target/portable-0.2.78/orange-media-worker.exe).Path
cargo test --locked -p orange-media-worker --test interop recording::silent_link::stale_media_cannot_confirm_a_viewer_until_the_same_connection_resumes -- --ignored --exact --nocapture
```

计数只涵盖上报过正数媒体字节的连接。首次上报、末次发送进度和关闭时间相对本场开始计算，观察时间使用 UTC。关闭时补报的字节计入总量，关闭时间不作为新的发送进度。异常退出或历史队列丢失时部分读数可能缺失。0.2.68 以前的场次保留原有记录，无法从重试次数还原每次发送。

列表显示每个目标最近 200 次连接，汇总包括全部已记录连接。脱敏诊断为每次连接导出一条 `output_connection`。按 `destination` 代号和 `stats.connection` 关联同场的 `viewer_check`。最新结果的 `sequence` 对应原始观察序号。记录不含服务器地址、观看凭据、请求编号、证据文件路径或文件摘要。

## 查看场次、检查录像与恢复

在独立窗口打开「场次与录像」。按标题、日期或编号查找最近 100 场。场次按本机时间显示。可核对每次录制和各分段的状态、大小、画幅与路径，查看目标的分钟级发送质量与中断记录。刷新时重新核对媒体进程是否仍持有场次锁。进程异常退出时，历史记录的结束时间取最近上报时间。

- 输出期间，三列电平来自最近的节目混音块，不能证明平台已收流。录像空间估算按平均写入速率计算。留意剩余容量、待写包数和最慢写入时间。磁盘出现故障时，若推流仍在继续且面板允许改录，可选择其他目录。
- 已结束场次可「检查结构」和「另存恢复副本」。副本只含完整媒体片段，分片 MP4 将重建索引。原件保持不变，副本登记到对应的场次和分段。手动选择其他录像检查时，副本不关联场次。可在工作台回放副本，也可用独立播放器核对。只有含同步闪光和提示音的 MP4 可以用于音画同步检测。
- 「导出脱敏诊断」写入新的 JSONL 文件，包含场次编号、时间、质量与故障统计，省略服务器地址、推流码、录制路径和播报内容。已有文件不会被覆盖。

## 回放已结束场次

打开「场次与录像」或旧房间的「场次记录」。在已保存的 MP4 分段或恢复副本旁点「回放录像」。若文件已移动，在「选择录像文件检查」选中本软件保存的 MP4，结构检查完成后也可以回放。独立回放窗口支持暂停、继续、前后各跳五秒及拖动时间条定位。切换记录、收起或关闭历史窗口会结束回放。结束本场后看不到回放按钮时，先刷新场次。

- 默认静音，显示文件的原声峰值。确认其他房间未采集系统声音后，可勾选「播放声音」用本机默认播放设备试听。默认音量 35%，修改回放音量不会修改节目音轨。发现本房间仍在输出时限制为静音。播放设备异常或改变后，检查设备并重新回放。
- 回放使用本机解码器，不调用模型、推流服务或外部播放器。窗口保持画幅，预览长边至多 720 像素，声音按 48 kHz 单声道试听。进度以解码时间线为准，有声回放由设备时钟驱动。界面按 40 ms 时间块取样，不能代替原始分辨率、逐帧或立体声校验。
- 本软件录制的完整 FLV 可点「转存 MP4 回放副本」。选择能容纳另一份录像的目录。转存只封装 H.264 和 AAC 原始包，不重新编码。原件保留，遇到同名文件自动另编号。从场次分段转存会把副本登记到同一场次。手动检查其他文件时另存的副本不关联场次。FLV 有不完整尾部时，请先「另存恢复副本」，再转存恢复后的完整部分。
- Windows 使用 [Media Foundation 定位](https://learn.microsoft.com/en-us/windows/win32/api/mfreadwrite/nf-mfreadwrite-imfsourcereader-setcurrentposition)，Mac 开发路径通过 [AVAssetReader 的读取区间](https://developer.apple.com/documentation/avfoundation/avassetreader/timerange)重新建立读取器。定位后按音视频时间戳推进。外部编码器超长关键帧间隔、受损码流或系统解码器不支持的规格可能无法定位或播放。

### 本机回放复验

准备与下文独立输出测试相同的媒体进程、空白目录和 FFmpeg。开发测试可用以下命令生成短 FLV、在场次中转存并复核，测试无需账号或真实输入。第二条命令用独立解码器检查两个文件及逐轨载荷和时间戳。实际使用时不依赖 FFmpeg。

```powershell
cargo test --locked -p orange-streaming --bin orange-streaming production::tests::local_recording_review -- --ignored --exact --nocapture
node tools/test-support/recording-review.mjs "$env:ORANGE_OUTPUT_TEST_HOME/review"
```

默认测试不打开播放设备。另行验证本机默认播放时钟时，可仅在本次测试进程设置 `ORANGE_TEST_SILENT_CLOCK=1`，播放增益固定为零。真实听感、耳机拔插和 Mac 原生行为需单独确认。

## 预载主持人

按[主持操作步骤](../packaging/windows/studio.md#独立窗口中的虚拟主持)准备本场。选中角色后可以单独预载，开场场景无需包含该角色。角色图层实际出现在输出画幅后才开始讲解。普通场景未启用主持时不读取主持内容作为播出配置。主持草稿不保存现场问题、回答审核文本或模型名称。结束后可以从「场次与录像」查看本场使用的角色版本、开场词、节目单和已审核资料。

现场交接以本场编号及主持版本校验。F7 从单独的控制连接请求接管，媒体进程确认对应的节目块已经提交给所有编码输出后显示交接时间。切场期间、备用状态或真人接管期间不能发起新的角色问答。点击暂停时，如果上一块音频仍在写入，先显示「正在暂停」，再显示最终停留位置。

## 中文语音提问

启用本场主持人后，可展开「本机问答模型 · 可选预热」读取本机已安装的 Ollama 模型或输入名称。预热只提交所选模型名称与运行选项，使用本机内存，服务仍可能卸载模型。进入输出时保留选择。取消或失败后可重新预热，普通节目不需要执行此步骤。

在独立工作台启用本场主持人，切入角色所在的场景，打开「本机模型问答」。点击「读取提问麦克风」后选择设备，按住按钮或 F8，确认出现电平后说话。默认松开后先核对转写，点击填入或替换，确认文字后再发给本机模型。可随时丢弃草稿。提问音频使用内存缓冲，最长 30 秒。节目麦克风是另一条音轨，若已送出，它仍可能播出操作者的声音。

- 主持正在讲解、生成或播报时，按住提问先暂停节目单并取消当前轮次。等待节目端确认当前轮次已打断且角色音轨已停声，继续按住才会打开提问设备。等待中松开、超过 3 秒、切换场景或主持变化均不收音。若取消提问，请按需手动继续节目单。待审回答要先由操作者处理。
- Windows 使用本机简体中文识别引擎。输入设备与提问模式只在本场使用。若语言组件不可用，可直接打字。
- macOS 开发包通过 Speech.framework 请求语音识别权限，并单独请求麦克风权限。仅在简体中文识别器可用、报告[支持本机识别](https://developer.apple.com/documentation/Speech/SFSpeechRecognizer/supportsOnDeviceRecognition)且请求要求本机识别时，才提交内存音频。缺少授权或本机能力时保留文字入口，不降级到联网听写。应用包内包含[语音识别用途说明](https://developer.apple.com/documentation/bundleresources/information-property-list/nsspeechrecognitionusagedescription)。
- 语音任务绑定场次、场景版本、主持交接和当前问答代次。失焦、Esc、收起面板、进入备用、真人接管或切场会取消任务。用户已经明确填入提问框的文字仍可修改。输入中断或过期结果不会自动提交。

### 调整本机问答速度

开启「本场启用主持」后，在「本机问答模型 · 可选预热」选择模型和 CPU 线程数。0 表示由模型服务决定，也可点「使用服务默认值」。先试默认值，再根据本机录像、编码负载和首音用时调整。增加线程数可能挤占直播资源。每次修改会清除上次预热提示，请重新预热、检查并确认本场。开播后线程数固定，实际采用的线程数由本机服务决定。

Windows 在按住提问期间准备本机识别器，松开后才送入本次语音。不带自定义人设、背景和商品知识的直接问答会提示模型先简短回答。人设、资料约束和人工审核继续生效。模型回答首段仅缩短开头连续为零的采样，最多缩短 200 ms，保留开口前 20 ms，不裁剪句间停顿或手动台词。

松键自动提问的首音读数下方分列转写后传递、模型生成、语音合成与等待播出时间。生成耗时包括本机模型检查和首句等待。审核模式下还包含人工审批。等待播出包括同步偏移和节目端编码提交。各阶段按同一轮相加得到总耗时，不能直接将各阶段的 P95 相加。

桌面进程可以通过 `ORANGE_OLLAMA_THREADS` 指定初始值。只接受正整数，最大为本进程可用逻辑处理器数与 64 中的较小值。超范围或无效值退回服务默认值。工作台中的显式选择优先。此项只影响本机模型的预热和提问，不随场景、房间包、账号或节目单移交。下面的 12 线程是本轮测试配置，不是其他设备的推荐值。

### 松键自动提问与计时

默认保留转写草稿。也可以先选好本机模型和提问麦克风，清空文字问题，勾选「松开后自动向本机模型提问」。这会跳过转写校对。请先核对回答方式。连续问答关闭审核时，模型会直接分句播报。开启审核或选择「单独回答观众问题」时，仍需人工批准回答。评论列表选答始终需要审核。

只有收音开始后明确松开 F8 或鼠标主键才会自动提问。达到录音时限、未收到松开事件、转写超过 15 秒、转写为空或设备中断都不会自动提问。更换模型、提问设备或问答方式，输入文字问题，按 Esc、失焦或收起问答区后，请重新核对勾选状态。自动提问不跨场次保留。

节目端显示最近一次成功出声的松键提问耗时。转写时间从工作台处理松开事件开始，包含音频收尾、识别和界面接收结果。首音时间再计入请求传递、生成、合成和本地节目提交，不包含观众端缓冲。审核轮次单独标注。统计只取同一模型最近最多 30 次已出声的直接回答，未出声或需审核的轮次不计入。

工作台和媒体进程分别检查场景版本、角色进程、主持交接、备用画面、对话记忆与当前轮次。自动请求在工作台发送后超过 2 秒才抵达媒体进程时会被拒绝。状态变化后请重新提问。

Windows 离线测试使用系统生成的「今天天气很好」验证听写，不启用麦克风。在下面的模型复验命令前设置 `$env:ORANGE_TEST_DICTATION = '1'`，还可使用合成问题测试经校对后的本机模型回答和接管。

```powershell
cargo test --workspace --locked --bin orange-streaming independent_recognition_from_synthesized_mandarin -- --ignored --nocapture
```

### 主持与真人接管复验

使用内置角色和测试图，不打开麦克风、摄像头或扬声器。先按下方「受控复验」准备程序、FFmpeg 与空白测试目录，确认本机有简体中文合成音色。两组测试使用不同子目录，可在同一根目录各执行一次。重复时改用新目录。

```powershell
cargo test --locked -p orange-streaming --bin orange-streaming production::tests::host::studio_script_handoff -- --ignored --exact --nocapture
node tools/test-support/studio-host-report.mjs $env:ORANGE_OUTPUT_TEST_HOME script
```

第二组需本机 Ollama 服务已运行，并有可用的本地模型。模型要能根据审核资料回答「试播杯」的颜色。以下示例使用本轮已安装的模型。测试程序不下载模型，人工修改与批准动作由测试模拟。

```powershell
$env:ORANGE_TEST_NATIVE_MODEL = "gemma4:26b"
cargo test --locked -p orange-streaming --bin orange-streaming production::tests::host::studio_review_handoff -- --ignored --exact --nocapture
node tools/test-support/studio-host-report.mjs $env:ORANGE_OUTPUT_TEST_HOME ai
```

验证脚本逐包检查视频时间，解码录制文件中的 AAC，分别测量角色首次讲解、交还后的续播和插播。接管前后各留 200 ms 余量，检查两次接管、最后一次交还后原有暂停以及等待审核时的静音。两组都在最后复验节目单和插播的语音打断，检查过期请求被拒绝、游标冻结和录音中的停声。测试直接发送按键对应命令，未打开麦克风。本用例只有角色声音，实际使用时接管会保留其他音轨。脚本还核对六个节目采样点的商品标题与字幕区域。交接回执耗时指媒体进程接受请求到编码提交的间隔，平台侧声音延迟需要单独测量。

### 独立工作台松键复验

仅在 Windows 使用受控测试目录。准备好本机 Ollama、已安装的中文模型、简体中文合成和听写组件及 FFmpeg。按下面的「受控复验」设置 `ORANGE_TEST_MEDIA_WORKER` 和 `FFMPEG_BIN`。本测试用内存中的系统合成普通话替代实体录音设备，通过工作台 UI 勾选自动提问并触发 F8，逐次检查媒体进程的回执。每次按住的时长取自实际合成问题的音频长度，录音线程在收到松开事件前不会交出音频。每种角色会运行 30 次直接提问及一次人工审核，后者还检查打断和停声。去掉 `ORANGE_TEST_F8_SERIES` 可只做一次直接提问及一次审核。

```powershell
$env:ORANGE_TEST_NATIVE_MODEL = "gemma4:26b"
$env:ORANGE_TEST_F8_SERIES = "1"
$env:ORANGE_TEST_DESK_THREADS = "12"
$env:ORANGE_TEST_F8_RTMP = "1"
$env:ORANGE_OUTPUT_TEST_HOME = (New-Item -ItemType Directory -Path "target/interop/f8-$([guid]::NewGuid())").FullName
cargo test --workspace --locked --bin orange-streaming production::tests::host::push_to_talk::release_dispatches_once_and_review_stays_mandatory -- --ignored --exact --nocapture
if ($LASTEXITCODE) { throw "松键提问复验失败" }
node tools/test-support/studio-dictation-report.mjs $env:ORANGE_OUTPUT_TEST_HOME
```

设置 `ORANGE_TEST_F8_RTMP=1` 时还会并行发送至本机回环接收器，去掉此项即可只录制。`ORANGE_TEST_DESK_THREADS` 通过测试面板设置本场预算，需在本机可选范围内。独立解码工具核对录像及可选回环文件的时间长度、每轮首音附近的声音和审核前的静音，并按最近秩法复算 P50 与 P95。审核前静音区间起于上一轮停声采样点，止于批准后的首音，两端各留 200 ms 编码余量。测试输入不包含真实房间或账号内容。[0.2.48 基线](evidence/windows-0.2.48-dictation.json) · [0.2.51 仅录制](evidence/windows-0.2.51-dictation.json) · [0.2.51 录制与回环](evidence/windows-0.2.51-rtmp-dictation.json)

### 热机问答和打断延迟

Windows 需本机模型、中文合成与离线识别、FFmpeg 和 release 版媒体及形象进程。以下命令直接测试媒体进程，通过本机回环收流。语音组从取得完整合成音频时才开始初始化识别器，不模拟按键期间的准备工作，也不经过工作台校对。模型回答按句播报。每次使用新的证据目录，模型和已安装的音色由测试机提供。

```powershell
$env:ORANGE_TEST_PROGRAM_WORKER = (Resolve-Path target/release/orange-media-worker.exe).Path
$env:ORANGE_OLLAMA_THREADS = "12"
$env:ORANGE_TEST_NATIVE_EVIDENCE = (New-Item -ItemType Directory -Path "target/interop/dialogue-$([guid]::NewGuid())").FullName
$env:ORANGE_TEST_NATIVE_MODEL = "gemma4:26b"
foreach ($voice in "1","0") {
    $env:ORANGE_TEST_VOICE_INPUT = $voice
    foreach ($actor in "orange-duck","studio-fox") {
        $env:ORANGE_TEST_CHARACTER = $actor
        cargo test --locked -p orange-media-worker --test interop latency::measure_thirty_warm_turns_and_programme_interruptions -- --ignored --exact
        if ($LASTEXITCODE) { throw "问答测试失败" }
    }
}
$env:ORANGE_TEST_CHARACTER = "orange-duck"
cargo test --locked -p orange-media-worker --test interop latency::cancel_before_first_speech_during_generation_and_synthesis -- --ignored --exact
if ($LASTEXITCODE) { throw "取消测试失败" }
node tools/test-support/dialogue-report.mjs $env:ORANGE_TEST_NATIVE_EVIDENCE
```

每组 30 轮，按从小到大第 15 和第 29 项分别计算 P50 和 P95。输出依次保留听写、提交问题到首句开始合成、合成到开始播放、开始播放到可闻事件、首音总时长、确认打断到节目停声的毫秒数。可闻事件取角色音轨首个超过能量阈值的 20 ms 窗口，计时包含编码与事件到达。阶段分位数不能直接相加。另在生成和首句合成中各取消 10 次，解码独立接收端的声音检查是否有迟到输出。完成采样不代表达标，请核对报告内的两项判定。[0.2.44 计时](evidence/windows-0.2.44-dialogue.json) · [0.2.45 计时](evidence/windows-0.2.45-dialogue.json) · [0.2.51 计时](evidence/windows-0.2.51-dialogue.json)

### 连续问答与观众选答

在「本机模型问答」中，连续提问可引用本场最近六轮已经播出的内容。打断后仅记住已播完的分句。结束问答后可点击「清空对话记忆」并确认。清空不改动已审核资料、节目单、录像或历史记录。若操作时正有回答，或又完成了一轮对话，媒体进程会拒绝过期的清空请求。

勾选「单独回答观众问题」后，输入或校对后的提问只使用当前问题、角色设定和可匹配的已审核资料。即使关闭了连续问答的审核，仍需核对并批准回答。这个选择在本场持续生效，取消勾选后可继续之前的对话。从评论列表选答则始终独立处理，评论不会用之前的问题推断「它」指的是哪件商品。团队执行节点也会区分观众选答和主持人的连续问答。

下列测试沿用上面的本机模型、媒体进程和隔离测试目录。它先询问一件测试商品，再比较独立提问、连续追问以及清空后追问引用的资料和回答。还会验证待审时的清空请求、过期确认和重复请求。

```powershell
cargo test --locked -p orange-streaming --bin orange-streaming production::tests::host::studio_isolates_viewer_questions_and_clears_operator_memory -- --ignored --exact --nocapture
```

## 评论选答与观看核验

[平台操作指南](../packaging/windows/platforms.md#独立工作台的观看核验与评论)说明如何标注推流平台、选择本场视频、筛选评论、提交本机模型审核和登记观看结果。不同目标各自记录发送连接和观看核验。选答以本场临时编号追踪，不把外部评论编号或昵称交给模型。对话请求包含选中的正文、角色设定与匹配的已审核资料，不带其他轮次的问题与回答。接管、失去形象或进入备用时，角色问答受原有播出控制约束。评论回答始终需要人工批准。

Twitch 目标使用[设备授权](../packaging/windows/platforms.md#在独立工作台连接-twitch)，手动输入本人频道的登录名与公开应用的 Client ID。频道必须与授权账号一致。收到平台的连接迁移要求时继续接收旧连接的事件，直到新连接就绪。普通断线时清空评论并重新订阅。家庭或办公室共享屏幕时，请先让工作台和授权浏览器离开采集范围。

YouTube 在 Windows 使用已授权账户的 DPAPI 文件。Mac 开发路径需要从受控启动环境提供 `ORANGE_YOUTUBE_CLIENT_ID`、`ORANGE_YOUTUBE_REFRESH_TOKEN` 及适用的 `ORANGE_YOUTUBE_CLIENT_SECRET`，仅在点击连接后调用。Windows 的授权文件不能随场景迁移至 Mac。未在 Mac 或真实频道完成授权验收。

### 受控评论复验

以下命令不需要真实平台账号。第一条使用虚构的授权回调和临时文件，只适用于 Windows。第二条通过本机 HTTP 模拟服务检查授权刷新、限流、失效游标、重放和撤销。第三条通过本机 HTTP、WebSocket 验证 Twitch 设备授权、令牌轮换、订阅、重连和消息清理。最后一组额外要求本机已有的模型、简体中文合成音色和 FFmpeg，沿用下文空白测试目录及媒体进程设置。重复执行需换新目录。

```powershell
cargo test --locked -p orange-team-server youtube::tests::authorization_file_round_trip_without_a_channel_or_database -- --ignored --exact
cargo test --locked -p orange-streaming --bin orange-streaming production::chat::tests::contract::refresh_limit_cursor_loss_and_revocation -- --ignored --exact
cargo test --locked -p orange-streaming --bin orange-streaming production::chat::twitch::tests -- --test-threads=1
$env:ORANGE_TEST_NATIVE_MODEL = "gemma4:26b"
cargo test --locked -p orange-streaming --bin orange-streaming production::chat::tests::studio:: -- --ignored --test-threads=1 --nocapture
```

最后一组分别让 YouTube、Twitch 模拟聊天室撤回第一条待审问题，批准第二条的修改稿，然后撤销模拟授权。测试验证本地录制和本机 RTMP 收流的音画，保存一条「受控接收端」观察，并检查历史和脱敏诊断。结果位于本轮测试目录内的 `audience/verified.json` 与 `audience-twitch/verified.json`。[Windows 复验数据](evidence/windows-0.2.53-studio-chat.json)。这类观察不能替代真实平台核验。

## 平台和数据

独立窗口使用 `SceneStudio` 目录内的素材与播出记录。[本机多房间](scene-studio.md#本机多房间)分别保存场景与主持人节目单，按房间编号查询场次。原房间和独立窗口的历史分开存储。它们在相同本机用户目录使用共同的推流目标锁，防止同时发送相同服务器和推流码组合。锁按目标摘要命名，进程退出后释放。两台物理机器仍需独立验证排他和接管。

Windows 使用 Media Foundation 编码。Mac 开发路径采用 [VideoToolbox 压缩会话](https://developer.apple.com/documentation/videotoolbox/vtcompressionsession-api-collection) 生成 H.264，用 AudioToolbox 做 AAC 编码。预编码一帧生成参数集，丢弃预热帧，正式首帧重新要求关键帧。两端复用 RTMP 发布、MP4 与 FLV 封装、场景合成与混音。Mac 的编码器支持、持续帧率、实际码率、音频起始延迟和语音合成均须原生验证。跨进程共享已接入 Mac Unix 套接字，设备权限、共享采集及断开重连仍需 Mac 实机检查。

## Windows 硬件编码

独立窗口和本机房间使用相同的编码器列表。Windows 默认编码器仍为系统 H.264 组件。选用硬件时，工作进程只激活本机当前枚举到的 NV12 转 H.264 设备。驱动需要支持逐帧低延迟输出和从关键帧开始编码。设备被移除或不支持所选组合时，检查失败。可减少画幅或切回系统默认后重试。

下面的 PowerShell 片段在已构建发布程序的仓库根目录执行。测试机只有一个硬件编码器时可直接使用。若有多个，先核对列表，再选取需要验证的项。单元测试检查横竖屏各自的帧数、时间戳与关键帧。互通测试需要准备好下节的 FFmpeg 目录。

```powershell
$env:ORANGE_TEST_PROGRAM_WORKER = (Resolve-Path target/release/orange-media-worker.exe).Path
$env:FFMPEG_BIN = (Resolve-Path target/interop/tools/ffmpeg/ffmpeg-9.0.2-essentials_build/bin).Path
[Console]::OutputEncoding = [System.Text.Encoding]::UTF8
$choices = & $env:ORANGE_TEST_PROGRAM_WORKER --encoders | ConvertFrom-Json
$devices = @($choices | Where-Object { $_.name -like '硬件 · *' })
if (!$devices.Count) { throw '没有发现硬件 H.264 编码器' }
$devices | Format-Table name,id
$env:ORANGE_TEST_HARDWARE_ENCODER = $devices[0].id
cargo test --workspace --locked --bin orange-media-worker hardware_video_pair -- --ignored --nocapture
cargo test --workspace --locked --test interop selectable_encoder_produces_native_sizes_and_rejects_missing_selection -- --ignored --nocapture
```

保持该环境变量并使用新目录，继续运行下节的独立工作台测试及[双路持续发送](endurance.md#持续发送)。工作台测试会要求预检明确返回硬件编码通过。用 `Remove-Item Env:ORANGE_TEST_HARDWARE_ENCODER` 清除测试选择后，可另起目录复验默认编码器。测试选择不影响日常工作台。

## 外部接流复验

按下节准备发布程序、FFmpeg 和空白测试目录。在独立工作台的隔离资料下运行以下测试。

```powershell
cargo test --workspace --locked --bin orange-streaming external_relay_reconnects_and_preserves_original_packets -- --ignored --nocapture
```

先拒绝错误接流码，再发布 640×360 25 fps 横屏信号。验证并发第二个上游被拒绝。断开后用同一场次切到 360×640 30 fps 竖屏。逐段检查两路本机接收器和 MP4 的画幅、时间戳与首帧，逐包对比原始压缩数据摘要并独立解码。结果在测试目录的 `passthrough/verified.json`。Mac 构建脚本开启回环测试时也会执行此用例。

## 备用场景验证

Windows 下先按下节准备媒体与角色程序、空白测试目录和 FFmpeg。以下测试仅采集专用窗口。关闭与重启角色的测试会核对并终止本次启动的角色子进程。

```powershell
$env:ORANGE_TEST_PROGRAM_WORKER = $env:ORANGE_TEST_MEDIA_WORKER
$env:ORANGE_TEST_NATIVE_EVIDENCE = $env:ORANGE_OUTPUT_TEST_HOME
cargo test --workspace --locked --bin orange-streaming local_backup_image_is_checked_frozen_and_recorded -- --ignored --nocapture
cargo test --workspace --locked --test interop -- protected_window_uses_silent_loop_until_manual_return renderer_restart_uses_frozen_scene_and_preserves_manual_cover probes_real_encoders_and_assets_without_starting_a_session_or_publishing --ignored --nocapture --test-threads=1
```

独立窗口用合成图片核对切换前后的画面和预检失效。窗口测试只在竖屏绑定受保护图层，隐藏该窗口后要求横竖两路和 MP4 同时显示三秒循环视频，静音状态保持到操作员确认。核对回环收流与录像的时间戳、备用视频颜色变化、恢复后音乐、监听静音和旧场景版本拒绝。整屏角色测试另核对渲染中断、重启、真人接管及全局静音。

### 备用视频读取失败与恢复

沿用上面的 Windows 环境，运行下列专项检查。测试生成带声音的三秒 MP4，在独立临时用户目录中导入。在播放期间仅对该测试文件加 Windows 读写范围锁，下一次循环重新打开视频时读不到数据。观察内置暂停画面后，依次尝试重载仍被锁定的文件、切到纯色备用卡、解锁并重载原视频、切回内置暂停画面、手动恢复主节目。收流只使用两个本机 RTMP 接收器。

```powershell
cargo test --workspace --locked --test interop locked_backup_recovers -- --ignored --nocapture
```

测试独立解码横屏、竖屏和本地 MP4，逐帧核对阶段边界、重载视频首帧与后续颜色变化。检查音频时间戳、备用中段静音和恢复后的音乐，核对过期控制与含角色的备用被拒绝。结果写入本轮 `standby-file-fault-*/result.json`。从上锁到检测到失败的时间包含已预读内容的播放时间，不能用作设备或平台响应时延。

## 受控复验

自动测试只用内置色条、测试音、示例文件及内置小橘形象。测试程序在子进程中设置独立数据目录，双路测试只建立 127.0.0.1 接收器。以下 Windows 示例要求已准备 FFmpeg 和 FFprobe。

```powershell
cargo build --locked --release -p orange-media-worker -p orange-avatar-worker
$env:ORANGE_OUTPUT_TEST_HOME = (New-Item -ItemType Directory -Path ("target/interop/studio-" + [guid]::NewGuid().ToString("N"))).FullName
$env:ORANGE_TEST_MEDIA_WORKER = (Resolve-Path target/release/orange-media-worker.exe).Path
$env:FFMPEG_BIN = (Resolve-Path target/interop/tools/ffmpeg/ffmpeg-9.0.2-essentials_build/bin).Path
cargo test --locked -p orange-streaming --bin orange-streaming -- production::tests::independent_ production::tests::interrupted_studio_history_and_copy --ignored --nocapture --test-threads=1
node tools/test-support/studio-output-report.mjs $env:ORANGE_OUTPUT_TEST_HOME
node tools/test-support/recovery-report.mjs $env:ORANGE_OUTPUT_TEST_HOME
node tools/test-support/monitor-report.mjs $env:ORANGE_OUTPUT_TEST_HOME
```

中断测试只会强制结束本次启动的测试媒体进程，检查意外退出标记和原文件字节，重建索引、登记恢复副本，并用 FFmpeg 独立解码。`interrupted/verified.json` 保存摘要和帧数。

输出测试目录内的 `output.html` 包含 9 份录像和收流回放。脚本逐包检查视频时间、独立解码音视频，再核对备用段的遮挡、恢复、静音和淡化。FLV 仅为网页播放作重封装，`verified.json` 记录原文件摘要。浏览器定位不作为逐帧测量依据。

`monitor.html` 按同一个节目采样点并排显示编码前缩略图和收流解码帧。报告脚本用 48 kHz 节目时间与实际帧率确定帧序号，计算同尺寸 RGB 平均绝对差。该数值用于发现取错画面，不代表网络延迟或平台画质。可给 `monitor-report.mjs` 追加第二个参数，指向保存同版本、同平台 `final-1.json` 等自检记录的目录。

Mac 上执行 [原生构建](scene-studio.md) 时默认运行本地编码器、录像、控制端断开和角色素材测试。需要测试本机中文合成时设置 `ORANGE_TEST_STUDIO_SPEECH=1`，另设 `ORANGE_TEST_NATIVE_MODEL` 会同时测试指定本地模型。需要双路回环时，先将 `FFMPEG_BIN` 设为包含 ffmpeg 和 ffprobe 的本机绝对目录，并设置 `ORANGE_TEST_STUDIO_LOOPBACK=1`。在构建输出的 `output` 目录运行同一报告脚本。请区分 Windows 测试、跨目标编译和 Mac 原生证据。
