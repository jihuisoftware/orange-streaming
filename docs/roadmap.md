# Orange Streaming 长期开发目标

执行中 · 2026-12-21 · 基于 0.1.20 工作区 · [开发进度与复验](progress.md) · [首发与完整版剩余工作](release-status.md)

The [implementation plan](plan/PLAN.md), [delivery checklist](plan/DELIVERY.md), [Windows release criteria](plan/FIRST_RELEASE.md) and [full release criteria](plan/FULL_RELEASE.md) now live in `docs/plan/`. Use this directory for earlier Goal references to the sibling `plan/` folder.

## 交付给谁，能完成什么

交付一套可独立安装的通用直播软件，先发布 Windows x64 版，随后正式支持 macOS。个人主播在任一平台用一台电脑就能完成采集、编排、混音、预览、直播、录制和回放检查。需要虚拟主持人时，可以把 2D、GLB 或 VRM 形象加入同一个场景。运营团队可以复用节目、安排多间房同时播出、审核互动并处理故障。

**第一条验收路径是普通直播。** 在没有安装 OBS、Ollama 和团队服务的机器上，创建房间，选择摄像头、应用窗口和麦克风，制作两个场景，确认预览，独立录一段再播放检查。随后向两个接收端开播，切换场景、静音、断开一路并恢复。下播后找到录像、时间、各路状态和错误记录。全程无需选角、安装中文语音或登录团队。

**第二条验收路径是混合直播。** 在同一场节目中，从真人开场切换到屏幕演示，再叠加可说话的虚拟讲解员。可以让角色答题、审核、打断并由真人接话。关闭角色或重启渲染进程时，背景、真人麦克风和推流继续工作。

[Capture history](native-capture.md#find-the-longest-capture-intervals) locates each layer's longest observed loss, near-black picture and unchanged sample on the programme timeline. The summary includes older takes beyond the detail list. [Recording links](native-capture.md#open-matching-recording-segments) use each sealed segment's own clock across splits, pauses and restarts.

## Windows 首发与 macOS 后续交付

当前开发与实测以 Windows 为主。macOS 桌面端是长期目标的必交项，两个平台分别验收和发布。建议优先用 Apple 芯片 Mac 验证，最低 macOS 版本与 Intel Mac 覆盖范围待实机评估。

The development build adapts the [preview to the measured viewport](scene-studio.md#small-windows-and-wrapped-controls) and separates [local timer checks from receiver checks](native-playlists.md#session-and-recording-deadlines). [Apple encoder timing](parallel-encoding.md#apple-encoder-timing) needs native verification on both architectures.

1. **从场景工作台起共用核心。** 同一 Rust 工作区维护场景、图层、动作、节目时钟、混音规则、推流协议和团队接口。用相同测试素材在两端核对布局、音画时序与节目行为。新增设备和系统调用放在平台适配层。
2. **Windows 先交付单机能力。** 阶段 1 在两端运行共享场景与时钟测试。阶段 2 用 Mac 实机提前验证窗口采集、系统音频、设备时钟和授权恢复，记录不可用能力。完成阶段 1–3 后，再用相同的普通直播流程在 Mac 上验证混音、预览、录制和双路推流。普通直播启动时不要求角色或语音引擎可用。
3. **macOS 独立发行。** 补齐 2D、GLB、VRM 混播、中文语音、AI 对话、场景切换、外部转推与团队工作台。交付签名、公证的 Mac 应用和安装说明，覆盖首次安装、权限引导、升级和数据恢复。两端均能独立开播，无需另一平台的电脑协助。

**跨平台迁移验收**　在 Windows 创建含图片、文字、摄像头和虚拟形象的横竖屏场景，导出到 Mac，修改后再导回 Windows。核对图层顺序、尺寸、裁剪、字幕及素材引用。设备、窗口、音色和本地文件缺失时提示重新绑定，未经确认不自动采集替代来源。场景包不携带推流码、登录令牌或系统授权。

**0.2.21 开发进展**　Windows 房间与独立制作窗口共用编辑器和场景校验。独立制作窗口和角色进程已通过 Apple 芯片目标的 Rust 检查。在 Windows 的三个独立目录完成同机往返演练，核对了图层、字幕、横竖版裁剪、隐藏媒体、角色、摄像头占位和移除设备标识。Mac 原生应用打包、权限、视频解码、音频、采集、开播及双系统往返未验收。[原生构建与交换复验](scene-studio.md)

**0.2.22 开发进展**　将音视频文件的时间戳取样、音频转换、播放控制与音画检测共用到独立编辑器。Windows 已完成文件解码、窗口视频播放与内存音频检查。Mac 的 AVFoundation 解码与 AVAudioEngine 试听通过 Apple 芯片目标静态检查，待 Mac 原生运行。两端默认输出设备、切换与断开需要实机检查。[媒体复验](native-media.md)

**0.2.23 开发进展**　独立场景编辑器接入 Mac 的 ScreenCaptureKit 窗口及显示器、AVFoundation 摄像头路径。两种 Mac 处理器目标完成严格静态检查，尚未在真机启动。开发包暂要求 macOS 14.0，正式支持范围待定。Windows 版验证了动态窗口采集、缩放自检和解除全部绑定。Mac 授权、实际设备、跨进程共享和音频输入仍待推进。[采集操作与验收](native-capture.md)

**0.2.24 开发进展**　独立编辑器与直播中控共用 48 kHz 的混音和路由实现。新增音频输入选择、调音、三路电平、回声保护和 10 秒 WAV 试录。Windows 用合成信号核对三种去向、静音及延迟。Mac 接入麦克风与系统声音代码。两端仍需实体设备和默认输出切换测试，Mac 需原生运行。[调音与实测范围](sound-desk.md)

**0.2.25 开发进展**　独立编辑器支持本地录像、横竖屏多目标、手动切场、静音备用和控制端退出收尾。Windows 版已用实际文件和回环接收端验证。Mac 媒体进程接入 VideoToolbox、AudioToolbox 与中文语音合成接口。Apple 芯片和 Intel 目标通过适用源码与测试静态检查，未进行原生编码和平台验收。[独立输出](studio-output.md)

**0.2.26 开发进展**　Mac 与 Windows 共用视频采集进程的订阅逻辑。独立窗口新增节目监看，显示最近的编码前画面并按画幅核对时间。自检增加后台取帧、预览断开和重接验证。Windows 已验证本机传输与实际回环，Mac 的 Unix 套接字、权限交接和设备仍需原生运行。[采集与复验](native-capture.md)

**0.2.27 开发进展**　预览与节目共用音频来源，分别读取、混音与断开。Windows 已完成跨进程合成音频连续性与服务退出重连测试。实际设备、默认输出变更及 Mac 系统声音排除待原生验收。[共享自检与混音验证](sound-desk.md)

**0.2.28 开发进展**　独立窗口接入场次历史、录像恢复、脱敏导出、F6 紧急遮挡和 F9 切场。Windows 已核对强制结束测试进程后的文件恢复，以及本机双路收流与录像的切场时序。[工作台操作与验收](studio-output.md)

**0.2.29 开发进展**　独立工作台可使用节目单、已审核商品和知识、角色版本专属人设和音色、人工插播、本机模型问答及 F7 真人接管。Windows 已用 2D、GLB、VRM 角色和本机中文模型录制复验。真实设备与观众端仍需核对。[主持与交接结果](progress.md)

**0.2.30 开发进展**　独立工作台接入目标平台标记、按连接登记观看核验、YouTube 只读评论、人工选答审核与播后追溯。通过本机接口模拟和真实本地模型联调，尚未使用真实频道。[评论与核验](studio-output.md#评论选答与观看核验)

**0.2.31 开发进展**　团队主场景支持节点本机显式授权。节点先从静音备用开始，丢失来源后自动保护，恢复需要确认。已在一台 Windows 电脑上用三个逻辑节点和受控窗口验证原节点停止、未授权节点接管及双画幅收流，物理节点与实体设备仍待测试。[节点操作与核验](team-scenes.md)

**0.2.32 开发进展**　新版节点接入 6 秒发送许可与 9 秒数据库独占期，执行记录区分失联判定和首次恢复发送。在同机双团队四路测试中，终止主监督进程至解码备用画面分别为 11.10 秒和 12.87 秒。物理双机、跨地域网络和平台播放器待验。[测量口径与实测](progress.md)

**0.2.33 开发进展**　推流目标独立检测对端反馈并在重连时请求关键帧。本机模拟四次连接未断开但数据停止传输，恢复转发后 1.09–1.12 秒内解出首帧。真实平台和公网仍待验收。[故障复验](endurance.md)

**0.2.34 开发进展**　已在 Windows 开发机用实际 MSI 从 0.2.33 升级，验证私有备份、还原、重新安装、回退和再次升级。独立工作台的 17 张历史表在还原前后逐行一致。干净系统、发行签名与 Mac 实机仍待验。[操作指南](../packaging/windows/studio.md#备份还原与版本回退)

**0.2.35 开发进展**　Windows 房间和独立工作台均可选用 H.264 硬件编码器。Intel Quick Sync 在 540p、720p、1080p 的 25 和 30 fps 组合下完成横竖屏同时编码。两轮 720p25 双路回环各持续至少 125 秒，未发现漏帧或重试。其他显卡、驱动和真实平台仍待验。[复验方法](studio-output.md#windows-硬件编码)

**0.2.36 开发进展**　Windows 硬件编码按画幅隔离。模拟竖屏编码卡顿和报错时，横屏音视频时间戳保持连续。竖屏恢复后从当前节目关键帧继续，故障期间已请求的紧急备用画面优先。显卡重置与物理断开仍待实测。[单画幅故障复验](endurance.md#单个画幅编码中断)

**0.2.37 开发进展**　麦克风和系统声音各自校正输入速率，支持在场次历史中查看缓冲范围和校正峰值。两路相反偏差的模拟声卡测试共检出 480 个脉冲，单路最大绝对偏差为 8.98 ms。四小时队列模型与设备实测分开记录，真实声卡和采集到观看端的时差仍待验证。[音频时钟与自检](sound-desk.md#音频输入时钟)

**0.2.38 开发进展**　独立工作台与 Windows 房间可在直播中单独切换、断开和重新接入麦克风或系统声音。新输入准备失败时保留原输入。合成信号实测覆盖横竖屏双路回环、独立录像、切换超时及监听保护。真实 USB 拔插和权限撤销仍待验。[操作和复验](sound-desk.md#播出中切换输入)

**0.2.39 开发进展**　独立工作台和本机房间可用已保存的场景制作静音备用画面。Windows 专用测试窗口隐藏时，横竖两路和本地录像同时切到循环视频，原窗口恢复后仍保持遮挡。另验证整屏角色重启不会解除人工遮挡。[操作与复验](studio-output.md#备用场景验证)

**0.2.40 开发进展**　遮挡期间可以更换备用场景或切回内置暂停画面。Windows 实测锁定备用视频文件触发读取失败后，双路回环和本地录像保持遮挡与静音。更换暂停卡、解锁重载及手动恢复均已逐帧核对。[文件故障复验](studio-output.md#备用视频读取失败与恢复)

**0.2.41 开发进展**　独立工作台可接入本机外部 RTMP 编码器，原画幅转推或录像。已在 Windows 验证错误接流码、重复发布拒绝、同场重连后横竖屏规格变化、双路转推与分段录像。Mac 接入同一工作台和原生构建回环测试，待实机验收。[接流操作](studio-output.md#外部-rtmp-接流)

**0.2.42 开发进展**　共用工作台新增本机多房间管理。Windows 验证了双窗口独占、两间房同时输出四路并录像、单房紧急遮挡与结束、历史查询隔离和双房资料还原。属于单用户单机短测。Mac 原生与两台物理节点的团队长播单独验收。[房间管理与复验](scene-studio.md#本机多房间)

**0.2.43 开发进展**　独立工作台的虚拟主持支持按住 F8 或按钮提问，先在本机转写，再由操作者校对、提交。Windows 已跑通合成中文问题、本机识别、商品资料问答、审核和真人接管。Mac 的语音授权和本机识别路径已通过两种目标的静态检查。真实麦克风、热机延时和 Mac 实机仍待验。[操作与复验](studio-output.md#中文语音提问)

**0.2.44 开发进展**　独立工作台可在开播前选择并预热本机模型，按住提问时先打断角色，等待节目停声确认。Windows 已测两类角色共 120 轮热机问答与播出中打断，另测 20 次出声前取消。打断确认到节目停声的四组 P95 均在 250 ms 以内，首音 P95 仍超 3 秒，耗时主要在生成首句。合成语音不能替代真实麦克风验收。[测试方法](studio-output.md#热机问答和打断延迟) · [分阶段计时](evidence/windows-0.2.44-dialogue.json)

**0.2.45 开发进展**　主持人可清空连续问答记忆，单独回答观众问题。独立工作台和团队评论选答使用独立上下文，须经批准后播出。用本机真实模型、临时数据库、模拟评论和回环接收器验证了单次选答记账与审批前静音。已缩短首句提示，合成语音两组首音 P95 仍超过 3 秒。[问答隔离](studio-output.md#连续问答与观众选答) · [团队复验](team-scenes.md#团队评论隔离与审核复验) · [计时样本](evidence/windows-0.2.45-dialogue.json)

**0.2.46 开发进展**　独立工作台接入团队房间、排期、中控和用量。成员可以将节目、主场景、备用画面与角色取回到新的本机排练房间。Windows 已通过临时 PostgreSQL、团队服务、桌面面板和本机副本还原测试。Mac 共用代码通过两种架构的静态检查，待实机复验。[操作入口](scene-studio.md#在独立工作台使用团队房间) · [团队复验](team-scenes.md#团队房间取回与还原)

**0.2.47 开发进展**　旧 Windows 房间与独立工作台可导出房间包，独立工作台导入为新房间。Windows 已验证旧库读取、全部场景与节目内容移交、修改后返回、角色原件校验、设备解绑和移交后 1080p30 录制。Mac 两种目标通过静态检查，尚未在 Mac 上完成往返。[操作方法](scene-studio.md#房间移交) · [复验结果](evidence/windows-0.2.47-room.json)

**0.2.48 开发进展**　独立工作台可显式开启松键自动提问，保留转写校对默认项和回答审批。Windows 由合成普通话驱动三种角色，验证 90 次直接回答、3 次待审回答和 24 次失效请求。已逐次核对节目首音与录像，三种角色的首音 P95 均超出 3 秒目标。真实麦克风和 Mac 实机仍待验证。[操作与计时](studio-output.md#松键自动提问与计时) · [逐轮样本](evidence/windows-0.2.48-dictation.json)

**0.2.49 开发进展**　独立工作台支持播出中开启本机监听，监看画面跟随播放时钟。Windows 核对了真实默认设备的静音写入和时钟，并用内存时钟验证音量、提问静音、路由切换和备用时断开。独立解码确认录像与回环的测试音保持连续。Mac 默认设备检测与 AVAudioEngine 播放路径待实机验证。[操作及复验](sound-desk.md#独立工作台节目监听)

**0.2.50 开发进展**　Windows 直播间总览和独立工作台可先做本机试录。用测试图和同步提示音检查录像、预览及回读质量。已从当次 MSI 取出程序，在中文和空格路径做横竖屏试录并独立解码。正式安装与干净机器验收仍待完成。[试录说明](scene-studio.md#第一次试录) · [解包实测](evidence/windows-0.2.50-programme.json)

**0.2.51 开发进展**　支持为本场指定本机模型的 CPU 线程数。Windows 可在提问期间加载识别器，直接回答先生成简短首句。工作台分项显示转写、请求传递、首句、合成和播出等待。指定 12 个 CPU 线程并使用合成普通话，在工作台录制与本机回环试播中，三种角色各 30 次直接回答的首音 P95 都低于 3 秒。独立媒体进程测试仍有一组超标。[实测范围和限制](progress.md) · [逐轮数据](evidence/windows-0.2.51-rtmp-dictation.json)

**0.2.52 开发进展**　Windows 可显式构建签名 MSI 和配套节点发行目录，支持独立验包。Mac 增加 Developer ID、强化运行时、上传公证和装订流程。已做 Windows 未签名演练与 Mac 脚本模拟。正式签名、真实公证和干净系统仍待验。[发行操作](release-signing.md) · [本次实测](progress.md)

**0.2.53 开发进展**　独立工作台增加 Twitch 本人频道只读评论，可在 YouTube 与 Twitch 之间选择一个来源。两种接口分别用本机模拟服务完成评论撤回、人工审核、真实模型与中文合成、录像、回环收流及场次追溯。真实频道和双平台同时试播仍待验。[频道授权](../packaging/windows/platforms.md) · [本机测量](evidence/windows-0.2.53-studio-chat.json)

**0.2.54 开发进展**　旧房间与独立窗口可直接回放已结束场次中的 MP4，支持暂停、定位和本机试听。FLV 可另存 MP4 副本。已在 Windows 验证转存前后音视频包及时间戳、定位画面、静音设备时钟与关闭释放。Mac 原生回放待验。[操作与复验](studio-output.md#回放已结束场次)

**0.2.55 开发进展**　Windows 安装包、播出节点和 Mac 构建脚本按各自目标收录组件清单、声明文本和角色署名。桌面可搜索、展开和核对声明。已核对 Windows 实际包和 Mac 交叉生成的清单。补充文本、SDK、音色和实际部署范围需在发行前复核。[构建说明与边界](release-notices.md) · [本机记录](evidence/windows-0.2.55-release-notices.json)

**0.2.56 开发进展**　团队播出加入逐目标、按代次的累计用量检查和异常提示。桌面和服务程序均能在本机复算新版 CSV。使用 0.2.55 旧节点程序及临时 PostgreSQL 验证数据库 13 升级到 14，在一台 Windows 主机分别复验双团队四路回环、节点进程失联、单路断线及对账。物理节点和 24 小时耐久仍待验。[演练与复核](team-scenes.md#用量异常与接管对账)

**0.2.57 开发进展**　独立资料管理窗口可创建、复核和还原本机私有备份。替换现有资料前再次核对清单和暂存内容，保留原目录。目录切换中断时暂停正常启动，由用户确认放回原件或保留两份。命令行还原继续拒绝已有目标。[使用说明](scene-studio.md#本机资料管理) · [验证范围](progress.md)

**0.2.58 开发进展**　独立工作台将录制和推流控制放在可调宽度的右栏，可同时检查预览与节目，顶栏保留输出状态和结束确认。录像预留空间可调，Windows 独立窗口可单次启用滚动保留。已复验本机双路切场、断线后恢复、结束取消、分段保留与源文件隔离。[工作台操作](studio-output.md#工作台布局) · [本次复验](progress.md)

**0.2.59 开发进展**　新增预览与节目两端的采集统计，支持按场景图层回看中断、恢复和尺寸变化。Windows 专用测试窗口已验证隐藏、调整尺寸、关闭、保护性遮挡、切场共享与分层延迟。实际摄像头、显示器和 Mac 仍待实机核对。[读数说明](native-capture.md#采集统计与复盘) · [测试数据](evidence/windows-0.2.59-inputs.json)

**0.2.60 开发进展**　独立房间可以明确授权后台继续播出，重开后接回原场次。在 Windows 验证了原控制进程退出、继续录像与回环推流、两次接回、正常收尾和外部接流重连。真实设备、平台和 Mac 实机待验。[操作与验证](studio-output.md#后台继续和接回)

**0.2.61 开发进展**　独立房间的草稿无法打开时，用户可在资料管理页检查后台场次、切到静音备用或确认下播。在 Windows 双房间四路本机回环中验证了故障房间的遮挡和收尾、另一房间的连续性，以及外部转推接回后的跨窗口下播。实机设备、平台和 Mac 待验。[操作与复验](studio-output.md#草稿无法打开时管理后台播出)

**0.2.62 开发进展**　独立工作台支持提前预载下一场景的图文、媒体首帧和角色，再由操作者选择切入时机与转场。在 Windows 验证了预载等待、取消、到期、备用保护、2D、GLB 和 VRM 角色预载后切入、双画幅回环转场及逐帧切换时刻。实机采集与 Mac 原生测试待验。[操作与复验](studio-output.md#预载下一场景)

**0.2.63 开发进展**　Windows MSI 检测到安装目录中的程序还在使用时会停止操作。已在开发机当前用户下实际验证两次录制分别拦截升级和卸载，录制结束后完成升级、重装、回退、再升级和卸载。正式签名、干净机器和 Mac 发行仍待验证。[机制与复验](release-signing.md#使用中的安装目录)

**0.2.64–0.2.65 开发进展**　[原生持续集成](../.github/workflows/native.yml)已在 Windows、Apple 芯片与 Intel Mac 间传递固定场景和旧房间，核对同一提交下的素材、横竖屏布局、角色和身份隔离。Windows 另做安装、录制期间升级保护、回退与再升级。Mac 内测使用本机临时签名，仍需正式签名、公证、真实权限与设备验证。[交付范围与待验项](release-status.md)

**0.2.66 开发进展**　独立工作台可在推流中确认停录、更换目录、试写后按本场画幅接着录制 MP4 或 FLV。已在 Windows 用真实可用空间变化触发预留保护，并复查横竖屏两路本机收流。详见[录像故障隔离](endurance.md#录像故障隔离)。

**0.2.67 开发进展**　切段时，旧段和新段分别收尾。遇到封装、写入或收尾故障，保留其他可完成的分段，停止本次自动删除。Windows 使用真实文件锁阻止上一段回填 MP4 时长，核对下一段可回放、上一段可另存恢复副本、两路推流无重连。[故障复验](endurance.md#mp4-分段收尾失败)

**0.2.68 开发进展**　独立工作台与本机房间按实际发送连接复盘，分开统计最新的平台观看结果和受控接收结果。重连后重新核验，脱敏诊断保留全部已记录的连接。[复盘步骤](studio-output.md#重连后核对观看结果)

**0.2.69 开发进展**　工作台新增[仅录像排练](studio-output.md#已配置平台时仅录像排练)和[一页开播指南](../packaging/windows/studio.md#一页开播指南)。支持暂存推流目标，用实际节目做本机排练，确认恢复并再次检查后再开播。外部 RTMP 可单独接流录像。

**0.2.70 开发进展**　[本机试录](scene-studio.md#排查试录帧率偏低)增加每帧处理耗时和采样数，失败时仍保留可用的数值。Mac 视频编码请求源像素缓冲池。共享音频诊断补充首块读后缓冲、最高缓冲以及两次读取的最长间隔，连续性标准不变。

**0.2.71 开发进展**　共享音频订阅在即将溢出时可先等待一次读取，环形缓冲仍限制在 7,680 点。节目和预览分别记录等待和超时。复验包括短时突发、慢订阅、清空和重新接入。[音频输入统计](sound-desk.md#短时拥塞与丢弃)

**0.2.72 开发进展**　独立工作台与本机房间共用完整推流地址拆分和专用 CA 设置。开播前可[逐路核对服务器及画幅](studio-output.md#确认各路服务器和证书)。Mac 30 fps 共享音频起播时多预留两个 10 ms 包，环形缓冲上限仍为 160 ms。

**0.2.73 开发进展**　Windows 打包改为使用独立的编译目录。新增[按版本生成和核对免安装目录](release-signing.md#本机打包与版本隔离)，保护原有开发版和已交付副本。

**0.2.74 开发进展**　[开场声音检查](sound-desk.md#开播前核对声音去向)区分推流、录像和监听，提示隐藏画面的音轨、未送出的麦克风和不同输出的音源差异。用独立接收端和本机录像分别解码核对。

**0.2.75 开发进展**　[多路观看核验](studio-output.md#重连后核对观看结果)汇总当前连接的人工核验结果，支持按目标快速定位。超过 3 秒未更新发送进度时，停止接受新的本机观看记录和该连接的评论选答。受控接收端保留独立记录，真实平台试播待验。

**0.2.76 开发进展**　[共享音频自检](sound-desk.md#共享音频启动与自检)区分首块混音失败、采样中断和采集实例变化，保留启动阶段可用的计数。共享输入首次读取前遇到短时积压，可等候一次混音腾出空间。清空后不回放旧包。

**0.2.77 开发进展**　[单路重试](studio-output.md#推流连接与恢复)加入等待倒计时和「立即重试」。旧指令、重复指令和其他目标的指令不能让健康输出断线。外部节目回环测试测量恢复监听至现场解码画面的耗时。

**0.2.78 开发进展**　开播前[估算上行和录像空间](studio-output.md#估算上行和录像空间)，区分回环与网络推流、仅录像和滚动保留。开播后汇总有新进度的发送速率，明确标示缺少读数的线路。

**0.2.79 开发进展**　共享音频采用有截止时间的[缓冲空间等待](sound-desk.md#短时拥塞与丢弃)，记录实测等待峰值和超时后丢弃的点数。用虚拟时钟模拟 Apple 芯片运行机的读取间隔，另验实际运行机。

**0.2.80 开发进展**　[媒体进程资源记录](endurance.md#媒体进程资源记录)覆盖本机场次与团队执行代次，显示 CPU、驻留内存和可取得的 Windows 专用显存。保留采样覆盖与中断信息。团队数据库升级到版本 15。

**0.2.81 开发进展**　正常下播时[并行结束各路 RTMP 发布](endurance.md#下播与接收端告警)，保留本机指令写出状态和上游结束原因。持续发送测试分别核对下播前后收到的接收端告警。

**0.2.82 开发进展**　增加[逐路试播复盘](studio-output.md#试播复盘)，按连接统计两路同时发送的累计与最长连续时长。受控接收端和平台观看记录分开统计，真实双平台长播仍待验。

**0.2.83 开发进展**　工作台可在本人授权的 YouTube 和 Twitch 评论连接中[按需查询开播状态](studio-output.md#查询平台开播状态)。查询与评论收取并行。平台返回值仅作提示，观看端结果仍需单独登记。

**0.2.84 开发进展**　普通打断与按键提问时对角色音轨做短淡出，保留其他输入。增加[混播打断与停声复验](studio-output.md#混播打断与停声复验)，在节目与场次历史里区分打断请求和停声回执。

**0.2.85 开发进展**　团队增加[逐目标发送质量与整场导出](../packaging/windows/team-service.md#逐目标发送质量与整场导出)。按执行代次记录实际发送帧率、视频帧间隔、出队时包龄、跳帧、丢包和重试。升级至数据库版本 16。

**0.2.86 开发进展**　团队中控增加[跨分钟视频发送停顿提示](../packaging/windows/team-service.md#检查视频发送停顿)。执行记录与离线复核统一计算相邻视频帧间隔，遇到换代或缺失分钟就分开统计。

**0.2.87 开发进展**　增加[双团队循环播出复验](endurance.md#双团队循环播出复验)，两间房分别执行切场、插播、打断与本地中文问答。四路接收端持续解码核对，交替检查单房播报隔离和双房同时负载。执行记录与离线报告可定位队列平均值连续上升的区间。

**0.2.88 开发进展**　Windows 媒体进程增加 [GPU 内存段采样与预算提示](endurance.md#gpu-内存段与预算)，可在工作台、历史、诊断和团队逐分钟导出中核对。专用显存计数与 DXGI 内存段用量分别记录。

**0.2.89 开发进展**　Windows 独立工作台可按房间[加密保存一组推流目标](studio-output.md#在本房间复用推流目标)，显式选择本场线路后仍需重新检查。目标不随场景、房间包或资料管理备份迁移。Mac 的 [Keychain 开发预览](mac-targets.md) 已接入同一套手动保存和读取流程，系统授权与正式签名版本仍需验证。

**0.2.90 开发进展**　录像回放增加[拍手对齐与逐帧检查](studio-output.md#用拍手录像对齐画面和声音)。Windows 和 Mac 共用手动标记、波形与统计逻辑，原生解码仍按平台验证。实际设备和平台端的同步另行验收。

**0.2.91 开发进展**　独立工作台支持[先录像再启用推流](studio-output.md#先录像再启用选定的平台)。本机场景与外部接流都可在同场中调整已预留的发送线路，并保留仅录不推的隔离排练方式。

**0.2.92 开发进展**　[外部接流与逐目标发包检查](studio-output.md#外部-h264-画面中断和恢复)区分上游关键帧标志与实际 IDR 视频包。连接仍在运行时，分别观察声音和画面有无发送进展。

**0.2.93 开发进展**　资料管理新增[还原内容预览](../packaging/windows/studio.md#还原前核对内容)，可在切换目录前检查备份内容和空间。安装回归增加逐步耗时、录制文件与场次记录核验以及独立工作台加密目标的保留范围检查。

**0.2.94 开发进展**　独立工作台可[同时接入多个评论源](studio-output.md#同时管理多个聊天室)。按推流目标分开处理频道授权、开播查询、评论去重和撤回。选答共用本场递增编号，每条仍需人工批准。真实平台联调待验。

**0.2.95 开发进展**　独立工作台和原有 Windows 直播间支持[本场定时结束](studio-output.md#本场定时结束)。媒体进程负责执行倒计时，后台接回、等待外部节目、暂停录像、停推和重连均沿用原截止时间。改动绑定场次和计时版本，到时走正常录制与推流收尾流程。

**0.2.96 开发进展**　独立工作台可在[倒计时或指定图层播完后自动切场](studio-output.md#安排下一次自动切场)。支持后台执行、手动提前、取消和备用保护。切场与定时结束各自独立，到时结束本场会终止未完成的安排。

**0.2.97 开发进展**　独立工作台支持[按列表进行场景轮播](studio-output.md#场景轮播)。可按时长或媒体片尾切换、设置轮数、暂停和提前切入。在后台继续时沿用本场已核对的场景与设备，提前准备下一项。进入备用或目标失效会停止轮播。

**0.2.98 开发进展**　独立房间可保存一份[轮播设置](studio-output.md#保存到本房间)，支持备份还原、移交清单预览和旧格式导出。轮播引用按每个场景的可移交内容复核。设备和推流授权不随轮播转移，导入后不自动开播。

**0.2.99 开发进展**　直播中控和独立工作台显示本次连接的音画连续发送时长，按两路目标的四条轨道取交集。结束后能在[试播复盘](studio-output.md#试播复盘)里区分总字节进度和音画同时发送，查看各轨发包间隔及重连后的新时段。平台授权、实际播放及观看核验仍单独检查。

**0.2.100** · The studio supports [answer replay reviews](answer-replay.md) after a session ends. Each check retains the original selection, destination, connection and answer generation. Platform and controlled recordings have separate correction histories. Live viewer checks remain independent.

**0.2.101** · [Transition rehearsal](transition-rehearsal.md) adds a two-canvas preview, frame stepping, video posters and eleven more effects for manual takes, automation and playlists. The studio edits the draft without starting an output. Physical-device and platform acceptance is deferred while feature work continues.

**0.2.102** · [Live cards](live-cards.md) support announcements, approved product and knowledge text, and moderated viewer questions. Operators review landscape and portrait layouts before showing a card. The local scene programme handles timing, cover and removal without an AI service.

**0.2.103** · [Card decks](card-decks.md) connect pre-show preparation with timed on-air graphics. The independent studio supports reusable lists, single-card recall, timed rotation, review, backup and optional room handoff. The worker runs the confirmed list against the programme clock.

**0.2.104** · [Scene cards](scene-cards.md) connect the scene playlist to a saved deck. The worker schedules one card per visit after the transition completes, with explicit text approval and a manual override. The [Pet Street room](../assets/templates/PetStreet.orange-room) demonstrates four shots and two orientations. Reading comments, choosing responses and integration with the Pet Street app are outside this example.

**0.2.105** · [Audience polls](audience-polls.md) let operators collect numbered votes from selected chats, check totals per source and preview the leading scene without changing the programme. Rehearsal works with local recording alone. A published result contains only the approved wording and aggregate counts. The platform acceptance gate remains open.

**0.2.106** · [Operator replies](operator-replies.md) combine the moderated inbox with approved product and knowledge entries. The presenter can speak the reviewed wording without model inference. The same material can fill an independent announcement during recording. Chat limits apply per account and source, and the journal records the drafting method.

**0.2.107** · [Scene narration](scene-narration.md) adds optional local speech to scene playlists. An operator approves specific card appearances. The worker prepares speech before the first take and uses the programme clock for both orientations and the audio mix. Handing control to a human cancels the remaining lines.

**0.2.108** · [Booking checks](booking-checks.md) assess one saved revision, route and time window before an operator books it. The service checks room and target conflicts, capacity, budget, stored packages and worker capabilities. Optional local model reports are independent of lease renewal. A booking still performs authoritative admission checks.

**0.2.109** · [Model preference](model-dispatch.md) connects the team booking check to optional initial dispatch. Each candidate must match the frozen show on its own. A bounded wait preserves fallback, and incident recovery bypasses the preference. Each generation retains its decision separately from current model availability.

**0.2.110** · [Live node transfers](node-transfers.md) let administrators move a sending team show between eligible nodes. The receiver acknowledges before the owner closes its sender. The next generation keeps the frozen booking, honours protected startup and records its assignment separately. This operation reconnects all destinations.

**0.2.111** · [Playback after recovery](recovery.md) tracks the first video report and explicit receiver confirmations per output and replacement generation. The loopback tests decode both canvases live during transfer, fallback and supervisor loss. Physical node and platform trials remain open.

**0.2.112** · [Team presenter controls](team-programme.md) use the frozen rundown and a generation-specific cursor. Operators can pause, resume, skip or select a segment. After a transfer or lease loss the new presenter waits for a confirmed choice, including after a return from the backup scene.

**0.2.113** · [Timed subtitles on local videos](media-subtitles.md) travel with the scene or room. A shared clip clock drives independently positioned text in both orientations. The editor supports cue review and time alignment from a paused preview.

**0.2.114** · [Media playback ranges](media-trim.md) let a layer play an excerpt of a video or audio file. Poster frames, playback, subtitle timing and media-end automation follow the same selection.

**0.2.115** · [Preview seeking](media-seek.md) gives each draft media layer a timeline, timecode controls and SRT navigation within its selected range. Persistent playback edits still require explicit application. The live programme runs on its own clock.

**0.2.116** · [Ending a show after the playlist](playlist-end.md) is an explicit decision at review. A timed closing shot or a non-repeating clip can finish the recording and all streams together. The worker runs the final hold on the programme clock, including in the background.

**0.2.117** · [Audio at recording boundaries](recording-boundaries.md) covers local programme shutdown and recording cuts. A pause or recording-only stop retains the final audio without stopping the live encoder. Externally supplied RTMP packets keep their original timing and payloads.

**0.2.118** · [Recording timing checks](recording-timing.md) support local review after an interrupted or completed show. The desktop flags large intervals, reversed or duplicate timestamps, missing audio and unusual differences in track endings. Operators can prioritize affected segments for playback. Real capture and platform acceptance remain open.

**0.2.187** · [Explicit MP4 audio timing](recording-timing.md#check-the-aac-start-of-an-older-mp4) carries the packet timeline into recording review. Legacy Orange recordings can be saved as separate copies with the same encoded media and a rebuilt index.

**0.2.119** · [Media layer fades](media-fades.md) follow the playback clock of a full file or a selected excerpt. Separate sound and picture settings travel with the scene and apply to rehearsal, recording and publication. Hardware and platform gates remain open.

**0.2.120** · [Scene layer motion](layer-motion.md) adds keyframes for position, size and opacity. Both layouts run on the scene clock, including the overlapping portion of a transition. Operators can rehearse and edit the first pass without changing the live programme. Device and platform gates remain open.

**0.2.121** · [Scene timers](scene-timers.md) connect a visible countdown to a prepared take, a playlist advance or a separately confirmed final stop. The scene clock includes the incoming transition. Physical acceptance remains deferred.

**0.2.122** · [On-air timer controls](live-timers.md) let an operator pause a single clock, review a new reading or restart an unlinked clock. A countdown linked to an automatic take or playlist uses the same frame deadline for the display and the action. Physical acceptance remains open.

**0.2.187** · [Capture binding review](capture-bindings.md) lists every local capture requirement. Operators can navigate to a layer and use an active preview for compatible, unbound layers in other scenes. Device identities stay local. The handoff fixtures now check dimensions, masks and loss protection as well as the absence of native bindings.

**0.2.187** · [Capture size locks](native-capture.md#lock-the-reviewed-capture-size) protect reviewed crops and masks. The worker checks the incoming picture on admission and before per-layer delay. A changed size can trigger silent standby even when a healthy device is still delivering new frames.

**0.2.123** · [Source masks](source-masks.md) cover selected regions in preview, recording and native composition. They travel with a layer and follow crop, rotation, motion and canvas changes. They do not change original assets. Verification on physical sources remains open.

**0.2.124** · [Asset-free layouts](asset-free-layouts.md) let creators exchange one or more scene designs without the original media, copy, asset identities or device bindings. The recipient chooses local replacements and checks both layouts before taking the new scenes live. Native Mac migration remains unverified.

**0.2.125** · [Team scene transfers](team-transfers.md) resume from an acknowledged upload part or a validated download range. The desktop keeps progress for the lifetime of the task. Deployment through production proxies, sustained poor connectivity and maximum-size packages still need field checks.

**0.2.126** · [Speech ducking](speech-ducking.md) can follow the microphone, the presenter or either input and lower media, system audio or both. Each output has independent detection and gain ramps. Live edits keep the current sends, devices and faders. Physical input levels, echo and native Mac behavior still need verification.

**0.2.127** · [Recording highlights](recording-highlights.md) turn a selected passage of a local recording into a separately playable MP4. The desktop checks the range and shows keyframe adjustments before saving. Original audio and video packets are preserved. Native Mac playback and physical storage faults still need field checks.

**0.2.128** · [Recording bookmarks](recording-bookmarks.md) connect live operator actions to post-show review. Each mark follows a specific recording run, file and presentation timestamp through splits, pauses and restarts. The session archive offers muted review and editable highlight ranges. The local clock still needs comparison with real platform playback.

**0.2.129** · [Instant replay](instant-replay.md) captures the recording mix in a bounded, optional buffer. A separate writer saves the latest decodable interval without opening old recording segments. Pause, input loss and format changes reset the buffer. Physical storage faults, platform playback and native Mac tests remain open.

For [delayed replays](replay-postroll.md), check the lead-in and subsequent frames across original segment boundaries. Verify independent cancellation, timestamp rollover, private audio isolation, external B-frame continuity, stereo AAC coverage and shutdown while waiting.

**0.2.130** · [Per-comment answer sources](answer-sources.md) let operators resolve ambiguous product questions using one to three reviewed entries from the room at launch. The worker checks the selected versions and keeps the turn separate from personal dialogue. Real platform and native Mac verification remain open.

**0.2.131** · [Catalogue updates](catalogue-updates.md) support CSV comparisons, per-entry approval and optional updates to matching rundown segments. One undo restores the previous draft if it is still current. The same editor works in the independent studio and Windows rooms. Real channel and native Mac checks remain open.

**0.2.132** · [Scrolling text](scrolling-text.md) adds repeatable or single-pass announcements to the studio and Windows room editor. Each canvas has its own placement. Both use the scene clock from the start of the take. Real channel and native Mac checks remain open.

**0.2.133** · [Live text controls](live-text.md) update existing titles and scrolling announcements on a programme frame. The operator can undo a temporary replacement by restoring the original wording. The current visit survives background handoff. Real channel and native Mac checks remain open.

**0.2.134** · [Presenter captions](presenter-captions.md) add separate landscape and portrait layout settings to the rundown. Rehearsal and native playout use the same renderer. The subtitle and product title move clear of an active information card. Native Mac, physical devices and live platform layouts still need verification.

**0.2.135** · [Image slideshows](slideshows.md) combine timed or manual presentations with other sources in a single scene. Image order, individual durations, source masks and per-canvas layout travel with the scene. Rehearsal and live transport remain independent.

**0.2.136** · [Slideshow automation](slideshow-automation.md) uses the same programme samples as the pictures. An operator can pause a linked presentation or revise its timing by changing pages. A saved playlist retains the hold condition. Stopping all outputs requires approval for the current run.

**0.2.137** · [Clean recordings](clean-recording.md) let the director compare two pictures in the draft and keep selected graphics out of recordings and replays. The renderer samples each input once. When streaming the same canvas, an additional local H.264 encoder serves the recording.

**0.2.138** · [Live output monitoring](output-monitoring.md) compares synchronized public and private pictures. The local listener can select the monitor, streaming or recording bus. Recording subscriptions are tied to a session, canvas and uninterrupted run. Physical endpoint and public platform acceptance remain open.

**0.2.139** · [Live layer controls](live-layers.md) let operators change multiple picture levels together during a scene. Landscape and portrait targets can differ. The worker preserves the live result and previous targets through a desktop handoff. A new visit starts with the original layout.

**0.2.140** · [Live media cues](live-media-cues.md) prepare one file position while the current scene keeps playing. An explicit confirmation updates both canvases and the selected audio routes. A failed preparation leaves the original player in place.

**0.2.141** · [Comment shortlists](comment-shortlists.md) preserve operator priorities across traffic bursts. Teams share a show-specific order with conflict checks. Expiry, moderation, approval and output permissions still apply. Platform acceptance remains open.

**0.2.142** · [Operator-written team replies](team-replies.md) support a shared review and an authenticated presenter command. Superseded drafts cannot be approved. Local completion and platform playback are tracked separately.

**0.2.143** · [Team answer history](team-answer-history.md) provides paginated, content-free records for operator and model answers. Review identifies the local question, responsible members, command outcome and programme timing. Viewer confirmation remains a separate observation.

**0.2.144** · [Withdrawing a team answer](team-withdrawals.md) can stop one selected turn during preparation, review or speech. The supervisor checks active selections between lease renewals and the worker reports a local release boundary. External notification and playback delays remain open.

**0.2.145** · [Presenter gestures](presenter-gestures.md) expose supported 2D, GLB and VRM actions during a show. Each request belongs to a live rendering process and the current visit. Local playback, speech and both canvases share a programme clock. A change of scene, human handoff or emergency cover ends the action.

**0.2.146** · [Scripted gestures](scripted-gestures.md) follow each segment’s speech and picture timeline. Openings play once per run. The studio, Windows rooms and team bookings preserve action times through edits and playback. Operators can take priority and inspect what ran.

**0.2.147** · [Programme versions](programme-versions.md) let the operator compare and reuse selected scripts and gestures from a local session or a booking in the same team. The destination retains its presenters, catalogue, output routes and review settings. The calendar flags unsaved changes before booking.

**0.2.148** · [Canvas editing](canvas-editing.md) adds edge and corner resizing, aspect lock, snap guides and alignment to a frame with optional margins. An in-progress drag blocks a new take from the editor. The two canvas layouts and individual motion keys remain independent.

**0.2.149** · [Source cropping](source-cropping.md) supports dragging a selection, moving or resizing it and matching a layer or aspect ratio. A proposed crop uses the draft compositor and keeps source masks in place. Each canvas retains its own framing.

**0.2.150** · [Layer reuse](layer-reuse.md) copies a selection from another scene or the current one. The editor keeps both layouts, stacking order, masks and media references. Operators can silence the new media layers and explicitly choose individual local device bindings. The group adds one undo step.

**0.2.151** · [Live media fades](live-media-fades.md) use the 48 kHz programme clock. Stream, recording and monitor can follow separate envelopes. Cuts and desktop reattachment retain the current values. Existing faders, route switches and the emergency mute still apply.

**0.2.152** · [Playlist audio](playlist-audio.md) ties optional media gain changes to the first frame of an accepted scene take. Planned gains can differ by output and persist through background playout. A live edit takes ownership of its selected buses until the next playlist run.

**0.2.153** · [Team media fades](team-media-fades.md) let an operator lower or restore media on all public outputs of a scheduled scene. The desk shows the last applied level, programme time and remaining fade. A new node waits on standby before starting at the booked gain.

**0.2.154** · [Standby and transfer](team-media-fades.md#standby-and-transfer) now let an operator choose how the scene media returns with the first primary picture. An expired request or a protected source fault leaves the programme on silent standby.

**0.2.155** · [Input mute locks](input-mutes.md) keep a microphone or system feed out of the stream, recording and monitor while scene audio continues. Applying a mix, switching devices and reattaching the desk leave the locks in place. Each release requires a separate confirmation.

**0.2.156** · [Voice questions](voice-input.md) use the live input locks before opening the question microphone. The operator can keep the mix for one question. This choice is independent of approval and automatic model submission.

**0.2.157** · The Windows room desk uses the same [voice controls](voice-input.md#windows-rooms) for a full-screen presenter and an avatar layer. The operator can warm a model before broadcast, review a transcript and opt in to release-triggered questions. The media worker checks the current renderer, session, approval policy and turn before accepting automatic submissions.

**0.2.158** · The [Windows room inbox](room-comments.md) shares the independent studio’s comment collectors and shortlist. Each selected reply stays bound to its session, source output and connection. Review requires the original selection to remain available. History retains the source and local answer number.

**0.2.159** · [Windows scene rooms](room-graphics.md) can show announcements, approved product facts and moderated comments. The operator can rehearse the Pet Street poll without a destination, count votes from two connected feeds, preview the winning scene and publish results separately. A missing desk expires the display even if the room keeps streaming.

**0.2.160** · The [Windows room desk](room-graphics.md#rotate-prepared-cards) can save, rotate and transfer a deck of timed announcements or product cards. Review covers all pages in both orientations. Editing a draft or clearing its saved copy leaves the current broadcast unchanged. A paused card stays legible even during entry or exit.

**0.2.161** · [Windows room playlists](room-playlists.md) run in the media worker. A room can rotate a saved set of scenes, display linked product cards, narrate selected entries and close all outputs after an approved final hold. Approval is local to a single run. Stopping rotation frees the switcher for a manual take.

**0.2.162** · [Windows scene rooms](room-switching.md) share the independent studio’s transition rehearsal, asset preloading and one-time switch controls. A confirmed target stays fixed across edits and desk restarts. The room overview identifies scheduled takes and playlist steps without displaying private scene names.

**0.2.163** · [Windows multiview](room-multiview.md) can monitor local rooms together, including both programme layouts, recording status and destination progress. Each tile has its own asynchronous connection. Emergency cover and return apply to the selected room and session. Exiting the overview releases the tiles.

**0.2.164** · [Team multiview](team-multiview.md) uses authenticated, bounded pages to monitor up to four shows and eight programme pictures at once. Operators can cover one scene programme while other rooms continue. A node transfer invalidates the old generation's pictures and commands. Revoking a viewer removes their live view on the next authorization check.

**0.2.165** · [Team alerts](team-alerts.md) record late starts, interrupted nodes, retrying destinations, stalled video, missing status, protected capture loss and failed or missed shows. The desktop separates unacknowledged occurrences from active problems. Acknowledgement is team-scoped and audited. Only fresh observations can confirm recovery.

**0.2.166** · [Show incident review](alert-review.md) links the alert inbox and schedule history to a timeline. Operators can examine a node change, see cumulative destination quality and separate acknowledgement time from recovery time. The desktop and the offline validator use the same CSV snapshot.

**0.2.167** · [Team output retry](team-retry.md) brings the local retry control to scheduled broadcasts. The service checks the operator, show, publisher generation and output. The publisher consumes a timer once, even with repeated requests or concurrent operators.

**0.2.168** · [Color transitions](transition-rehearsal.md#try-the-color-transitions) run on the same sample clock as existing fades. The studio can rehearse both layouts, apply exact sRGB colors to manual takes, automatic takes or individual playlist entries. Existing scene packages remain readable.

**0.2.169** · [Manual recording splits](manual-recording-split.md) use the recorder's existing keyframe and delayed audio handling. The operator can cancel a pending request until the next usable keyframe enters the queue. A rollover already underway takes precedence.

**0.2.170** · [Windows rolling retention](rolling-retention.md) can keep selected files, including the current one and previously completed segments. The output writer arbitrates requests against expiry using the original file handles. Extra files consume additional disk space.

**0.2.171** · [Scene overview](scene-overview.md) gives each editor a six-scene page of paired thumbnails. It uses verified local pictures and replaces live sources and videos with placeholders before rendering. Selection uses the normal preview and save path.

**0.2.172** · [Multi-layer editing](layer-arrangement.md) can position a selection as a unit, line up individual layers and distribute gaps on both layouts. The editor stages each change in a temporary scene until the operator applies or cancels it.

**0.2.173** · [Live captions](live-captions.md) support per-canvas speech and product heading visibility, restyling during a phrase and restoration of launch settings. A single session-scoped edit applies both views at the same programme time.

**0.2.174** · [Backup voice](backup-voice.md) lets a local operator preload one approved recording, play it on demand or use it once if speech synthesis fails before a local answer or announcement begins. Human takeover interrupts playback.

**Local comment review** · [Manual drafting during model failure](draft-recovery.md) preserves the active viewer question and approved material choices when generation fails or the operator stops it. The original review deadline and withdrawal rules stay in effect.

**Local scene switching** · [Recall a recent scene](scene-recall.md) for preview after a completed take. The operator can return to a previous shot with the usual preload and take controls, including after the desk reconnects.

**0.2.175** · [Slide transitions](slide-transitions.md) move either the incoming or outgoing scene in four directions. The same motion, shadow and programme clock apply in transition rehearsal, local scene controls and playlists on both canvases.

**0.2.176** · [Switch recording folders at a keyframe](recording-relocation.md) during local recording and simultaneous streaming. The same run retains its audio, canvas, container, reserve and rolling policy. The writer can keep recording to the original directory if the new one fails its initial write.

**0.2.185** · [Mix loudness](mix-loudness.md) follows the stream, recorder and monitor independently. Rehearsal can reset measurements without interrupting the trial. The live worker continues through desk handoff and records minute and closing readings.

**0.2.177** · [Speech compression](speech-compression.md) controls microphone and presenter dynamics independently on the 48 kHz programme clock. Each stream, recording and monitor mix uses only its own routed signal to compute gain reduction.

**0.2.178** · [Watch platform status](platform-watch.md) at a one, three or five minute interval for a connected YouTube video or Twitch channel. The desk tracks status changes per destination and stops polling after an output connection change, revoked access or an ended broadcast.

**Team usage** · [Monthly room comparison](room-usage.md) ranks rooms by committed amount, programme time or retries. Operators can find rooms with gaps or rejected checkpoints and inspect their individual shows. The report keeps the existing per-show rounding and budget policy.

**Media preparation** · [Loop a proposed excerpt](media-trim.md#loop-before-applying) on the draft canvas before saving its boundaries. The editor holds manual takes during rehearsal. A paused frame remains usable as an edit point when the next decoder block is late.

**Live recording review** · [Check a saved replay while broadcasting](instant-replay.md#review-a-saved-replay-during-the-show). The studio and Windows room console share a muted player with waveform inspection. Saving another clip leaves the current review in place. Operators can [save a silent highlight](recording-highlights.md#silent-copies) from that pinned replay. Verify both live receivers and the original recording continue unchanged, even if another replay finishes before export.

**Presenter handoff** · [Prepare a chosen rundown segment](host-return.md) while a human is in control. A separate confirmation starts that segment from the beginning. Ordinary return preserves the existing cursor and pause state.

**Team scheduling** · [Reserve daily or weekly shows](booking-series.md) in one transaction. The operator can inspect conflicts and monthly totals across all dates. Nodes receive independent, frozen shows that can be cancelled separately.

**Team calendar** · [Browse earlier bookings and reschedule an unclaimed show](rescheduling.md). The service preserves frozen content and rates while moving the reservation and alert watch together. A change of start time invalidates older edits.

**0.2.179** · [Inspect team databases before deployment](team-upgrades.md). Operators can start without automatic migration or apply a checked upgrade during a maintenance window. The portable and node manifests both report the database version used by the packaged service.

**Local audio monitoring** · [Warn on sustained silence](silence-watch.md) separately for the public and recording mixes. Programme samples drive both timers. Session history distinguishes acknowledgement, recovery and interrupted observation.

**Local connection recovery** · [Restart one active output](manual-reconnect.md) without changing its destination settings, the other senders or the recording run. Each request is bound to the current connection. The sender history distinguishes operator restarts from automatic retries.

The 0.2.179 development preview adds [room image replacement](image-replacement.md). A single reviewed draft edit updates selected stills and slideshow pages, checks inherited masks and leaves the on-air scene running. Public platform, device and macOS runtime trials remain open.

The Windows development preview adds [black and still picture alerts](picture-watch.md) for each publishing orientation and the recording. They use the programme clock and remain independent of the desktop connection.

[Parallel encoding and frame timing](parallel-encoding.md) overlap work for different pictures while keeping one programme clock. Both the live desk and the native trial report can show the three stages of the slowest frame.

[Multi-output encoder recovery](recording-encoder-recovery.md) bounds the wait for independent pictures. A stalled clean encoder can recover into a new recording part while healthy publishers continue. For a [brief local recording delay](recording-encoder-recovery.md#a-brief-delay-on-a-private-recording), verify one sealed file with the original video and AAC timestamps at both rates and two uninterrupted receivers. Retain the 55 ms shared wait, one request per encoder, the current-keyframe recovery rule and isolation across pause, replacement, cover and timed stop.

[Local-time scene changes](clock-takes.md) let a running studio or room session start a reviewed transition at a fixed local time. The worker retains the absolute deadline after the desk detaches and cancels a missed cue.

[Timed scene playlists](timed-playlist.md) can start a reviewed sequence at a fixed local time within a running studio or room session. Only the first visit uses the wall clock. Later entries follow the programme clock.

[Timed publishing controls](timed-publishing.md) let a running studio recording enable or stop selected destinations at a reviewed local time. The worker checks for programme changes before starting a route. Stop actions are independent of input health.

[Independent publishing windows](publishing-windows.md) let a running studio recording use different start and stop times for separate platform destinations. Each approved stop stays bound to its own group.

**0.2.180** · [Build and check one Windows beta set](windows-beta.md) containing the recent studio previews. The installer, portable workspace and node package use the same executable copies. The team database remains at schema 26.

The independent studio and Windows room inbox now support [local viewer mutes](viewer-mutes.md). Operators can withdraw questions from one account on one source while keeping poll eligibility independent.

[Recording-only comment rehearsal](comment-rehearsal.md) covers local moderation, question cards and reviewed presenter replies. Live provider checks remain separate.

**0.2.185** · [Live hold timing](live-hold-timing.md) lets an operator extend or shorten one fixed playlist visit in a studio or local Windows room. The worker retains the preloaded scene, card timing and reviewed duration for the next round.

**0.2.187** · [Hold incoming comments](comment-hold.md) by phrase or review every new question from one source. The studio and Windows room desks keep held messages outside the answer queue and the programme until a separate operator decision.

**0.2.185** · [On-screen replies](live-cards.md#reply-on-screen-without-speech) let operators respond to a selected question with approved facts or custom text. The source stays linked for moderation and withdrawal in both the studio and Windows scene rooms.

**0.2.181** · [Operator holds](operator-holds.md) let a presenter finish a product demonstration or audience Q&A before advancing a scene playlist. The worker waits for a new confirmation on each visit, including after the desk reconnects.

[Timed microphone releases](timed-microphone.md) let an operator make a short contribution using the existing microphone routes. The worker restores the lock on timeout, standby, a capture change or a new mix.

[Node maintenance checks](node-maintenance.md) show current playout, transfers and the next 24 hours of bookings on the team's registered routes. The desk suggests distinct eligible spare nodes for sending shows. Only the existing transfer workflow can change a publisher.

For [live handoffs](node-transfers.md#capacity-during-a-handoff), race two teams for the final target slot. Check that only one source releases, a different process cannot use the receiver's seat and normal recovery resumes when priority expires. Repeat with independent physical supervisors before release.

For [whole-show maintenance planning](node-maintenance.md#keep-one-node-throughout-a-show), check for a forced mid-show switch even when every interval has a matching. Preserve eligible live suggestions when feasible, distinguish exhausted searches from proven conflicts, and verify that the report changes neither bookings nor leases. Re-run the individual transfer check before acting.

**0.2.187** · [Overlapping shows](node-maintenance.md#compare-overlapping-shows) compare demand on the same spare nodes throughout the next 24 hours. Inspect the maximum shortfall and the shows involved, then compare the proposed live transfers with the best possible reassignment for that interval.

**0.2.186** · [Layout memories](layout-memories.md) let an operator return to a wide shot, close-up or presenter inset with a single reviewed change. Each shot includes both position and picture strength.

**0.2.186** · [Combined placement and strength](live-placement.md#move-and-fade-on-the-same-frame) uses one confirmation and one frame boundary for both canvases. The move and fade can be reversed together after reconnecting the desk.

[Live placement](live-placement.md) lets local operators move and resize several on-air layers in one reviewed change. Each canvas has independent targets. Masks, authored opacity, running audio and the clean recording rules remain in force.

[Guided presenter answers](guided-answers.md) cover one-off product and knowledge questions without a provider feed. The local operator chooses launch materials and reviews a manual or model draft. This path leaves ongoing conversation memory and platform answer counts unchanged.

[Native playlist checks](native-playlists.md) exercise the packaged media worker in two stages. Local controls run without a decoder installation. A separate loopback stage checks timed starts, operator releases and the last encoded packets on both canvases and the recording.

[Live countdown adjustments](take-delay.md) let operators pause, resume, extend or reset a confirmed relative scene delay without releasing the prepared scene. The worker retains the timing across desk reconnection and records each edit in the session history.

[Session mixer memories](mix-memories.md) let a local operator store two live mixes, compare their sends, gains and processing, and recall one on a programme block. The worker keeps them across desk reconnection and discards them on audio capture turnover.

[Publishing window edits](publishing-windows.md#change-the-cutoff-without-interrupting-an-output) move a group's cutoff before or during transmission. Extending publication requires another programme review. Shortening a live window still works during source loss.

[Planned recording moves](recording-relocation.md#plan-a-one-time-move) switch the next eligible keyframe to a reviewed directory after additional recorded time or a low-space reading. The recording worker preserves the plan across normal part rotation and checks the destination again before writing.

[Poll runoffs and repeats](audience-polls.md#break-a-tie-or-repeat-a-question) support a second vote without re-entering choices or reconnecting chats. The independent studio and Windows scene rooms preserve original scene links through multiple rounds and require a fresh display confirmation.

**0.2.182** · The [Windows beta](windows-beta.md) delivers these previews together. A dedicated Start menu shortcut opens the independent studio with its output controls. The rooms and profile manager entries remain available. The release keeps team schema 26 and the existing portable scene and playlist formats.

[Encoder timing and frame preparation](parallel-encoding.md#native-frame-preparation) separate dispatch and codec time by output. Windows x64 uses an optional vectorised NV12 conversion with a portable fallback. The programme still rejects late pictures, even after a cover or a scene change.

For [concurrent Mac video encoding](static-encoding.md), compare still slides, one-second loops, changing overlays and immediate covers on both architectures. Decode the sweep, flash and cut at 25 and 30 fps. Retain the shared 55 ms limit and zero-skip checks for deferred publishing and disk pressure. Verify the first changed frame, refresh keyframes, timestamps and both playlist receivers, including a moving programme with no opportunity for reuse. For prepared sweeps, compare both independently decoded subscriber intervals to the full programme. Check at every phase that a join cannot force a live submission while the two-entry sequence matches.

The Apple silicon development build can prepare the same NV12 input with [NEON row conversion](parallel-encoding.md#native-frame-preparation). Native encoding and receiver checks remain required for both orientations. The 55 ms dispatch deadline and zero-skip checks remain unchanged.

**0.2.187** · [Intel Mac video input](parallel-encoding.md#native-frame-preparation) can use the same video-range NV12 conversion directly in a two-plane Core Video buffer. The [native receiver checks](native-playlists.md#independent-mac-receiver-tools) provision their decoder independently of the desktop application.

[Dual-output quick trial](dual-trial.md) exercises landscape and portrait RTMP on loopback while recording locally. An optional 22-second rehearsal reconnects either publisher once and checks all four recordings, including the uninterrupted peer and main programme. No platform settings or physical inputs are required.

**0.2.183** · [Corner zooms](corner-zooms.md) keep one live composition stationary as the other grows or shrinks. The same lower-left and lower-right anchors work in rehearsal, manual takes and scene playlists. Format 7 preserves the four effects across room transfers.

[Recording deadlines](recording-timer.md) close the current file while the programme and configured publishers continue. The worker keeps the deadline through pauses and background operation. A new recording run starts without a countdown.

[Repeated audience questions](repeated-questions.md) rank matching pending messages by distinct accounts on the studio and team desks. Operators inspect original comments before any individual action. Local recording rehearsal can exercise the view without a platform or model.

[The operator prompter](prompter.md) can open and save local scripts, match each section to a saved scene and follow confirmed takes. The [four-stop Pet Street guide](prompter.md#present-the-pet-street-tour) works alongside the existing scene cards. No model or voice service is required.

**0.2.184** · The [Windows beta](windows-beta.md) includes [built-in room examples](starter-rooms.md) for guided Pet Street rehearsal, an editable product presentation and a corner zoom playlist. Each preview renders both orientations before the operator creates a new local room.

**0.2.185** · [Input picture checks](native-capture.md#check-an-input-under-the-overlays) distinguish new frames from changed content in camera, window and display layers. The operator can monitor a source underneath moving overlays and review peak times per take.

## 已有基础与缺口

| 能力 | 现有基础 | 需要补齐 |
|---|---|---|
| 节目输入 | 本机 RTMP 转推、整屏角色、无角色场景、图文和媒体、Windows 窗口与设备采集、指定来源中断保护、同房间预览与后台共用视频采集、透明形象混播、抠像、调色、旋转镜像、圆角边框、淡化、擦除、推移、开合、圆形和角落缩放转场 | 摄像头实机共享与拔插验收、真实幕布调试、复杂场景性能与 macOS 来源 |
| 音频 | 按键语音识别、WASAPI 监听、四路调音与延迟、讲话压低、麦克风基础降噪、输出限幅、推流与录制独立选源、逐路监听、输入时钟校正、采集图层画面延迟、测试信号 MP4 偏差图 | 真实麦克风与回环验证、监听回声与拔插实测、真实设备时差和长播漂移校准 |
| 输出 | 本机开播检查、可选画幅与帧率、目标码率、Windows 软件和硬件 H.264 编码器选择、RTMP/RTMPS、每路重连与监测、FLV 与分片 MP4 录制、滚动保留和中断恢复、本机紧急备用与静音、结束确认、脱敏诊断 | 更多硬件编码器和驱动验收、实体慢盘和写满验收、平台侧质量与长播 |
| 互动与运营 | 多轮对话、节目单、商品资料、人工审核、评论采集器、本机真人接管与交还角色 | 真实麦克风和模型的交接联调、真实授权频道的评论与观看验证 |
| 团队与发布 | 房间、场次、排期、权限、节点接管、账单、团队场景库、跨进程场景交付、MSI 和节点 ZIP | 实体设备绑定及物理节点演练、大包与弱网验证、正式发行证据 |

现有实现继续沿用。保留外部 RTMP 直接转推与整屏角色直播。外部编码包直接转推保持原画幅，若以后要把外部流作为可裁剪图层，需要单独实现解码与合成。

## 开发顺序

每一阶段交付可运行版本、回归测试和可复查的结果。下列编号描述通用直播的开发顺序，原 M0–M10 的历史交付证据继续有效。

### 1. 独立节目源与场景工作台

For [mixer memory fades](mix-memories.md#fade-between-two-mixes), verify different starting levels on each bus, immediate silence on disabled sends and sample-level alignment with manual and automatic scene changes. Check a detached schedule, a direct mixer override and a locked input.

Test [scheduled mix recall](automatic-mix.md) with a detached controller, paused and early takes, and invalidation after a mixer edit. Verify the applied sample on both orientations, recording and monitor, including session history.

For [scene changes with mix recall](scene-mix-take.md), check both output layouts and every audio bus at the same programme sample. Verify that an invalid recall keeps the outgoing visit and that master mute survives a dissolve.

Use [white balance and midtones](white-balance.md) to match cameras, media and presenters. Verify that a masked or partly transparent patch cannot serve as a neutral reference, that the second orientation remains independent and that the clean recording retains color correction on included layers.

The development build supports [per-layout shadows and glows](layer-shadows.md) on visual layers. Verify masked sources, transparent presenter edges, motion, live fades and clean recording on both canvases before use.

根据[开源项目调研和现有代码对照](open-source-review.md)，先用测试源打通节目输入、时钟和输出，再接入真实设备。保留目前的 Rust 媒体进程。

- 第一项交付是无角色的测试节目。来源决定播什么，图层决定出现在哪里，输出决定录制或推到哪里。支持只预览、只录制、只推流和边播边录四种组合。此阶段用测试写入器验证输出启停和隔离，真实录像在阶段 3 验收。
- 预览可以单独打开，未选择任何输出时不能把房间标为直播中。仅录制无需填写推流地址。增加旧房间、外部直转、整屏角色三组回归。

- 一个房间保存多个场景。支持创建、复制、重命名、排序、删除、撤销与重做。旧房间升级后保留角色、目的地、节目单和历史。
- 桌面提供场景列表、来源列表、画布、属性和混音区。素材可复用，图层分别保存位置、尺寸、裁剪、层级、锁定、显隐和透明度。横屏与竖屏可独立排版。
- 预览和正在播出的画面分开。先预加载并确认下一场景就绪，按节目时钟同时切换横屏、竖屏和音频路由，失败则保留原场景。先验收直接切换，再加淡入淡出和快捷键。

**首个可验收版本**用纯色、测试图、文字和透明图片完成两个场景的编辑、保存、重开和切换。两个接收端分别核对画幅、图层顺序和切换时间，切换期间不断流。此版本可在没有摄像头和平台账号的环境中验证。

**0.2.15 实测范围**　工作台可添加[绿幕示例](../assets/templates/OrangeLive.orange-scene)。横竖屏分别保存图层效果，已核对示例预览、场景包迁移、双画幅本地收流和 MP4 回放。实体摄像头、真实幕布、不同光照与发丝边缘仍待验证。[复验记录](progress.md)

### 2. 原生采集与混音

For [Windows node deployment](node-package.md), verify the extracted ZIP offline against the portable build. Reject unlisted files, mismatched schemas, swapped executables and a rewritten manifest paired with a different worker. Check the refusal before opening PostgreSQL or starting any candidate worker.

Windows 0.2.191 includes the [installed decoder check](native-media.md#check-the-installed-decoders). Exercise built-in fixtures through the same player as scene media and retain per-format results. Verify failures are isolated, no assets remain in a user profile and a report cannot overwrite an existing file.

For [deep Windows media folders](native-media.md#deep-local-folders-on-windows), verify import, native playback, sample position after seeking, scene transfer and a recording round trip. Preserve the original file and collision behaviour. Check ordinary folders and both Apple targets as well.

For [timed microphone recovery](timed-microphone.md#recovering-from-an-audio-interruption), stall the reader until the source loses continuity. Confirm that the first resumed block on all three buses contains only the other sources, the connection is unchanged and a new confirmation is required. At both 25 and 30 fps, check that the recovered reader has headroom for the next packet. Require nine protected blocks, one interruption and fresh audio on all three buses after renewed approval. Run the [packaged check](timed-microphone.md#check-the-packaged-microphone-lock) and the Rust trial separately on each release architecture. Keep the last completed stage and the observed counters on failure. Use the scene mixer's runtime for the check. Record [all nine interruption counts and eight read intervals](timed-microphone.md#read-the-nine-protected-blocks) to locate another break without exporting source identifiers or audio. Include a near-full queue immediately after a deliberate microphone flush. [Exercise coalesced input](timed-microphone.md#how-the-reader-handles-a-burst-after-release) when the queue is still below its first read threshold. Require the subscriber to preserve every fresh sample on timely reads, keep the preview independent and discard both unread portions on a second flush. Retain the 60 ms wait and 160 ms age limits.

Check the [opening audio plan](sound-desk.md#开播前核对声音去向) against actual monitor samples and both decoded recordings. Verify that hidden video and presenter warnings follow the output canvas, recording exclusions and independent sends.

Check [window recovery](native-capture.md#restore-the-selected-mac-window) with the selected window continuously listed and again with it removed. Confirm that retired callbacks cannot restore a hidden surface and a replacement between pulls clears both the preview and programme delay history.

For [Mac monitor output selection](sound-desk.md#select-a-playback-device-on-mac), verify a non-default playback clock, same-name outputs, the default changing during a session and the selected device disconnecting. Check for feedback and continuity in a separate recording.

For [three-band speech EQ](speech-eq.md), measure microphone and presenter changes independently. Verify the monitor signal, decoded landscape and portrait streams, isolated recording send, live return to flat, interruption and mute boundaries at the programme clock.

For [opening input protection](opening-inputs.md), check the first frame of each layout and clean recording, the first mixed block on all three buses, independent release and reattachment. Keep physical device and platform checks separate.

The development build supports [session-wide visual capture controls](capture-curtain.md). Check both sides of transitions, delayed source copies, clean recordings, stale release requests and controller reattachment.

For [individual capture holds](capture-holds.md), check the delayed picture on both orientations and clean recording. Verify that another instance continues moving, audio stays live and release cannot replay frames from the held interval. Check producer loss, standby and a new scene visit.

Check [live programme masks](output-masks.md) at 25 and 30 fps. Verify atomic changes to two layouts, independent removal, background handoff, transition and graphic coverage, clean recording, audio and receipt timing.

For [opening programme masks](opening-masks.md), check the first decoded frame and the sample-zero receipt on each affected canvas, both direct and staged launch configuration, independent release and additive preset import. Reject a changed launch review or an unconfigured target canvas.

- 每个来源区分预览、送入节目、送入录制和本地监听。预览同一摄像头不会再打开一份设备。来源停顿或恢复时，按[场景故障用例](scenes.md)检查输出连续性。

- 支持摄像头、单个窗口、指定显示器、图片、文字、本地音视频文件。设备可选择分辨率与帧率。媒体文件支持播放、暂停、循环和播完隐藏。
- 多个场景共用同一设备。窗口关闭时显示占位图，禁止自动切到整个桌面。设备拔插时提示恢复或重选。明确标示正在采集、录制或播出的内容。
- 麦克风、系统声音、媒体文件和角色语音分别提供电平、增益、静音、监听和同步偏移。支持基础降噪、限幅和背景音乐自动压低。切换场景时同一来源只混入一次。
- 语音识别、节目麦克风和本机监听分别控制。新房间默认关闭节目麦克风，监听调音不改变观众听到的音量。

**验收**在无模型、无角色参与的条件下，完成摄像头画中画和窗口演示。分别拔掉摄像头、关闭窗口、切换播放设备，检查其他源持续工作、未选内容不泄露、节目没有双声或监听回声。

**0.2.14 实测范围**　同一 Windows 测试窗口从全屏切到画中画，预览退出再接入，前后使用同一采集实例。模拟摄像头验证不同限宽与帧率、短暂停顿和过期画面清理。真实摄像头、显示器、音频设备和大画幅长播仍待验证。[复验记录](progress.md)

**0.2.16 实测范围**　对同一测试窗口设置不同图层延迟，独立回放测得 25 fps 相差 10 帧，30 fps 相差 12 帧，均对应 400 ms。同步检测已复核测试信号录像里的已知偏差。该检测不覆盖真实设备时差、整场漂移或平台播放。[复验记录](progress.md)

Verify [fixed recording windows](recording-windows.md) with the desk detached, a paused recorder and an external relay whose publisher arrives after the end. Check the local file and both publishing connections independently.

The [recording start countdown](recording-start.md) can run without an attached controller. Verify cancellation, stale requests, a changed directory, waiting for an upstream keyframe and uninterrupted local receivers.

### 3. 推流、录制与现场控制

Check [one-second slide reuse](static-encoding.md#one-second-slides-between-clock-boundaries) at 25 and 30 fps with cuts between clock boundaries. Verify both IDRs, the colour sequence, joins, timestamp continuity, payload limits and independent receiver skip counts on both Mac architectures.

For [room health monitoring](room-multiview.md#find-a-missing-track-or-an-active-warning), distinguish missing packets from silent or static media. Check independent audio and video stalls on an external relay, one-incident acknowledgement, a fresh incident after recording resumes and the ability to enter standby while monitoring.

For the [local room overview](room-multiview.md#protect-a-clean-only-layout), verify that a private recording cannot appear on the wall even after the desk requests it. Check the image boundary after masking and moving layers, status-only fallback with older workers and independent audio mixes when previews share a JPEG.

For [live programme stills](live-stills.md), verify the original landscape and portrait pixel dimensions, visible overlays, separation from the clean recording, stale session and privacy checks, and uninterrupted local receivers. Include a recording-only room and a clean-only rejection.

For [mixed opening layouts](static-encoding.md#preparing-an-opening-before-the-programme-clock-starts), run a live landscape animation alongside a still portrait and a clean recording. Decode all three at both rates. Verify that hiding a movie for one layout leaves its audio routes intact and that the visible movie starts at its original first frame.

For [opening preparation on a Mac](static-encoding.md#preparing-an-opening-before-the-programme-clock-starts), check both live and clean outputs from sample zero. Confirm independent keyframes after interruption and exact cover timing. Record startup cost separately from live encoder time. Keep native receiver, storage and timer checks strict.

For [returning slides and loops](static-encoding.md#returning-to-a-scene), verify every decoded frame on a full stream and a new subscription. Measure repeated picture counts, encoder wait time and missing frames independently on both Mac targets. Check recovery during an interrupted transition and keep the 55 ms dispatch deadline.

Check [backup recovery timing](recording-relocation.md#check-a-storage-interruption) against the actual receiver video. Require a native keyframe request on a generated show, unmodified upstream packets on a relay and an incomplete backup if audio never arrives. Verify that the live status and redacted session export agree.

For [storage fault recovery](recording-relocation.md#arm-a-backup-directory), verify a single approved switch while publishing to two destinations, one recording run, an uninterrupted countdown and successful playback of the new file. Preserve earlier segments and verify a recording-only case with the desktop detached.

For [external RTMP openings](relay-start.md), verify that enabled destinations retain a recent starting IDR while connecting. Compare each received AVC and AAC packet with the recording. Exercise a long handshake, a disabled route and a failed attempt independently.

**0.2.188** · [Connection recovery](dual-stack.md) now tries another server address while a preferred route is still waiting. Record the selected family and address attempt number per actual sending connection. Tests continue to require an independently decodable output after recovery and uninterrupted healthy destinations.

The development build adds an [explicit RTMP and RTMPS connection check](route-check.md). The desktop can distinguish network, TLS and RTMP failures without a stream key. Normal preflight stays offline. Confirmed publication and viewer verification remain separate.

- 开播前检查设备、素材、推流参数、编码器与磁盘空间。选择输出画幅、帧率、码率和可用编码器。保留同规格编码复用、每路启停与独立重连。
- 支持仅录制、仅推流、边播边录。可设置目录、容器、分段和保留规则。写入失败或磁盘满时停止受影响的录制并提示，推流继续。异常退出后可定位并播放已完成分段。
- 中控显示当前场景、音量、帧率、丢帧、码率、连接状态、重试、录制时长和可用空间。提供紧急静音、备用画面、后台接管、结束确认与脱敏诊断。

**验收**完整跑通第一条路径。分别模拟慢盘、写满、采集停顿后突发送帧、反复暂停和异常退出。用独立播放器核对录像和收流文件，确认健康推流继续，所有已完成分段可播放。记录最后可解码帧与中断时刻的差值，先验证一种可恢复的录制格式，再增加其他格式。

**0.2.13 实测范围**　已对 Windows 测试窗口执行缩放、隐藏、恢复、关闭和转场期间断开，核对双画幅回环收流、本机录像和监听的[短测结果](progress.md)。普通图层中断时保留其他源，受保护图层中断时整场静音并切备用，返回需人工确认。外部 RTMP 直转仍由上游切换。摄像头和显示器断开、双平台观看端及持续运行仍待验收。

**0.2.17 实测范围**　增加单文件长时同步检测和分目标的分钟质量记录。已用本机双路回环验证跨分钟重试、重新发送、健康路连续性与片头两分钟后的偏差。真实平台恢复、双节点耐久和长播资源趋势需要单独判定。[测试步骤及限制](endurance.md)

**0.2.18 实测范围**　双路播出时模拟写入停顿、剩余空间低于预留值和部分写入后返回磁盘已满，核对了改用其他目录、分段恢复和反复暂停。模拟只存在于测试程序中。真实满盘、突然断电和故障硬件仍待验收。[验证步骤](endurance.md)

**Recording reuse in development** · [Select an exact recorded frame](recording-stills.md) in the archive, inspect it at its recorded size and save a PNG for a cover or image layer. The local check decodes adjacent frames independently and verifies the flash boundary. Live replay remains read-only.

### 4. 可选虚拟主持人与内容制作

For [question timing](question-timing.md), measure text submission and automatic speech release separately. Verify the reported programme sample against recorded speech for 2D, GLB and VRM presenters. Exclude approval waits from direct-answer percentiles and keep the two input windows independent. Compare the same 30 distinct prompts using [two and six prior exchanges](answer-history.md). Require the correct model and catalogue scope, stale-request rejection and viewer isolation. Confirm that increasing the limit restores retained exchanges and that an explicit clear removes them.

With [optional history preparation](answer-preparation.md), compare the same prompts at the full six-turn limit. Record background work, post-submit response time and whole-series elapsed time separately. Verify that preparation stays silent, cannot mutate the conversation and yields to an incoming question. Verify a mixed series with rapid questions, protected input, idle gaps and one-shot skips. Confirm the original six-turn context, exact attempt counts, rejection of stale controls and separate reporting for cancellations after dispatch.

For [interruption timing](interruptions.md), verify duplicate requests, an immediate new operator line, a missed encoder submission and a team withdrawal followed by an emergency cover. Match the rolling voiced percentiles to the actual stop receipts. Measure decoded audio on the monitor, recording and receiver separately.

[Live announcement narration](card-narration.md) covers unscheduled product lines and selected pages in a rotating deck. Check explicit voice approval, pause, early advance, recording routes, overload rejection and silent viewer content on both desks.

- 2D 图层角色、Blender GLB 和 VRM 1.0 都能输出透明背景，作为普通图层缩放、遮挡、移动和隐藏。保留角色独立排练、资产校验、版本冻结和回退。
- 保留口型、眨眼、动作、角色人设与音色。支持文字和按键提问、流式中文回复、字幕、人工插播、审批、打断及恢复节目单。允许不调用模型，按固定台词播报。
- 运营人员可编辑节目单、商品资料、知识与审核话术。真人接管时旧回答停止，恢复后不会重复播报。模型离线时仍可播真人画面和预录素材。

**验收**分别用 2D、GLB、VRM 完成第二条路径，检查明暗背景边缘、横竖屏字幕安全区、打断和渲染故障恢复。按[场景实施计划](scenes.md)复验。

### 5. 平台互动与团队播出

For [lost comment pages](comment-recovery.md), compare an ordinary retry to a cursor reset. Cover stale confirmations, lost drafts, duplicate text, account changes, pending and active replies, a second healthy source and both local receivers.

For [local answer withdrawals](comment-watch.md), disconnect the selecting desk during review and during playback. Confirm that an unrelated desk cannot prolong an answer, stale renewals cannot resurrect it and the recording and healthy outputs continue. Verify actual silence in the recording and at the receiver.

For [team audio delivery](team-audio-alerts.md), verify independent audio and video incidents, an older node without track clocks, acknowledgement scope, recovery after fresh evidence and redacted CSV review. Verify migration from schemas 25 and 26 on disposable databases before upgrading a deployment.

For [live tickers](live-ticker.md), verify the two directions on both programme layouts, a time-limited moderated reply, withdrawal of a simulated question, and exclusion from the clean recording. Keep live platform testing separate.

For saved tickers, check a mixed rotation with a clear gap, a delayed scene cue in the other direction and both orientations in decoded output. Check the Windows room save and reopen path, pause, early advance and redacted history. Keep still-card links compatible and require fresh confirmation after direction edits.

The development build adds [portable poll collections](poll-collections.md). An operator can prepare an ordered question list, verify scene references in another room and run each poll with explicit approval. The local list contains no chat subscriptions or ballots.

[Poll follow-ups](poll-followups.md) connect an audience choice to a saved announcement. Verify the final tally, original choice after a runoff, matching deck content and a fresh operator confirmation. Confirm the announcement remains independent of the poll and cannot trigger a scene take.

For [presenter reactions](keyword-replies.md#let-the-presenter-react), check the approved action against the first card sample, the first matching rendered pose and the decoded character region. Withdraw a reply during a greeting and confirm that manual and scheduled actions retain priority. Include a silent studio scene and a Windows room.

For [portable keyword lists](keyword-replies.md#reuse-a-trigger-list), check exact matches and conflicts across all selected titles and phrases. Require the same saved cards in the receiving room, a fresh source choice, renewed presenter permissions and review of each response. Verify that local tryouts, blocked messages and edits during review cannot trigger output.

For [keyword replies](keyword-replies.md), require session-specific approval of fixed responses, source selection, rate and time limits. Check stale input, moderation, source changes, explicit stop, graphic priority and privacy on both desks.

**0.2.186** · [Queued show checks](booking-checks.md#recheck-a-queued-show) verify the exact versions booked for one occurrence and check which processes and nodes currently meet its requirements. Later draft edits do not redirect the scan.

**0.2.186** · [Saved room verification](booking-checks.md#verify-a-saved-rooms-packages) lets the operator check the complete primary, backup and actor packages before booking. It can detect a same-length substitution that the quick scheduling check cannot.

- 维护[平台能力矩阵](../packaging/windows/platforms.md)，分别记录推流、开播确认、观看、评论权限和实测日期。优先用已获授权的平台完成真实试播。
- 实现评论去重、筛选、待答队列、人工选答、审批和播后追溯。授权失效或接口限流时提示并允许恢复，媒体输出不依赖评论服务。
- 团队共享场景模板、角色、素材和节目版本。排期前检查执行节点是否有对应设备、文件、音色和模型。接管时，本机摄像头或窗口不可用就切换到事先指定的备用节目。
- 验证角色权限、撤权、审计、定时开停播、防重复推流、节点维护与接管。用量、配额和账单可追溯到房间与场次，重连不重复计费。

**0.2.19 实测范围**　PostgreSQL 17 临时库验证了升级、跨团队隔离、备份还原、场景版本冻结、主进程退出及素材损坏时的静音备用播出。两个逻辑节点运行于同一台 Windows 机器。普通场景、带角色场景和旧排期均有回环收流证据。[团队场景交付与限制](team-scenes.md)

**0.2.20 实测范围**　团队直播中控可同时切换横竖两路到静音备用或内置暂停画面，再确认恢复主场景。本机七次切换逐帧核对通过，涵盖接管后恢复、透明角色与中文播报。强制退出后接管涉及重新连接，真实平台延迟、物理双机、设备绑定与超长运行仍需验证。

**验收**两个团队各自管理一间直播间，故障期间互不影响。用真实授权频道完成一次观众留言、运营选答、审核、角色回答和观众侧回看的全过程。

### 6. 稳定性与正式发行

- Windows x64 签名 MSI、播出节点发布包、版本校验、干净安装、升级、卸载重装、备份还原与回滚。保留房间数据和素材，导出记录中不得包含密钥。提供安装、直播、诊断和恢复手册。
- 分别建立 Windows 和 macOS 的构建、自动测试、设备联调、真实平台试播与长时间运行记录。每次保留代码版本、系统版本、芯片、步骤、数值、产物位置和未通过项。模拟测试与真实环境分开标记。

**耐久实测进展**　0.2.17 的[四小时双路本机回环](endurance-windows.md)完成发送、逐包时间戳检查和全程解码。两个接收文件各有 14,407 组配对。保留帧率波动与停止告警。真实平台观看、真实采集和物理双机耐久仍需按下表验收。

## 正式发布的验收标准

这些数值沿用项目规划，是待验收目标。正式支持的分辨率、编码器和并发上限按目标机器实测结果公布。

| 维度 | 通过条件 |
|---|---|
| 节目质量 | 以 720p、25 fps 为基础规格。独立接收端的音画偏差 P95 ≤ 100 ms，长播没有持续漂移。桌面监听延迟单独测量。 |
| 互动体验 | 预热后从语音输入结束到节目中该角色首音频 P95 ≤ 3 秒，打断确认到旧回合音频停止 P95 ≤ 250 ms。混播时真人声和音乐保持连续。分别记录模型、硬件、每轮时延和样本量。 |
| 真实平台 | 两个不同的授权平台同时试播 4 小时，保留两端观看记录和单路故障记录。至少一个平台完成真实评论选答。 |
| 故障恢复 | 目标恢复网络后 30 秒内回到可解码画面。节点确认失联后 90 秒内出现备用或恢复画面。健康路不中断，同一目的地无重复发送。 |
| 耐久与隔离 | 两个团队、两间房、两个独立工作节点、每房两路输出，连续运行 24 小时。周期性切场、插播和打断，记录资源、队列和掉帧，无持续积压、跨团队访问或未恢复的崩溃。 |
| 桌面交付 | Windows 和 macOS 各自在实机上通过普通直播与混合直播，验证安装、升级、恢复、设备断开与权限拒绝后的处理。两端完成场景包往返导入。 |

## 首轮范围取舍

优先完成阶段 1–3 的单机普通直播。角色功能和团队服务在每阶段做回归。账号申请、设备准备和基线采样可提前开展。暂缺账号或硬件时使用测试源与本地接收器推进，保留相应实机验收项。

浏览器源、专用游戏捕获、采集卡专项适配、虚拟摄像头、回放缓存、插件接口、更多传输协议与 1080p60 性能档可单独排期。首轮用窗口或显示器采集覆盖软件和游戏演示，逐项记录兼容性。
