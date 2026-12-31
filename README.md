# Orange Streaming

**0.2.189 development preview** · [Team audio delivery alerts](docs/team-audio-alerts.md) · [Upgrade a team database to schema 27](docs/team-upgrades.md). The Windows beta below uses schema 26. Back up the team database and schedule an off-air upgrade before starting the new service.

**Windows 0.2.188 beta** · [Start here and verify packages](docs/windows-beta.md) · [Check a server](docs/route-check.md) · [IPv4 and IPv6 recovery](docs/dual-stack.md) · [Export a recording frame](docs/recording-stills.md) · [Capture bindings](docs/capture-bindings.md) · [Built-in starter rooms](docs/starter-rooms.md)

Open the independent studio, choose **房间管理 → 从示例新建…** and preview a Pet Street tour, product demo or corner zoom rehearsal. The rooms work offline. Creating one leaves publishing and recording off.

Orange Streaming is a Rust desktop studio for live production, local recording and multi-destination streaming. Windows x64 is in beta. The macOS build is in development. Ordinary broadcasts run without an avatar, OBS or an AI service.

[Developer guide](CONTRIBUTING.md) · [Team alerts](docs/team-alerts.md) · [Show review](docs/alert-review.md) · [Retry one output](docs/team-retry.md) · [Team multiview](docs/team-multiview.md) · [Room multiview](docs/room-multiview.md) · [Room scene switching](docs/room-switching.md) · [Room playlists](docs/room-playlists.md) · [Room cards and polls](docs/room-graphics.md) · [Room comments](docs/room-comments.md) · [Voice questions](docs/voice-input.md) · [Input mute locks](docs/input-mutes.md) · [Team media fades](docs/team-media-fades.md) · [Playlist audio](docs/playlist-audio.md) · [Live media fades](docs/live-media-fades.md) · [Layer reuse](docs/layer-reuse.md) · [Canvas editing](docs/canvas-editing.md) · [Arrange multiple layers](docs/layer-arrangement.md) · [Source cropping](docs/source-cropping.md) · [Programme versions](docs/programme-versions.md) · [Scripted gestures](docs/scripted-gestures.md) · [Presenter gestures](docs/presenter-gestures.md) · [Withdrawing an answer](docs/team-withdrawals.md) · [Team answer history](docs/team-answer-history.md) · [Team replies](docs/team-replies.md) · [Comment shortlists](docs/comment-shortlists.md) · [Live media cues](docs/live-media-cues.md) · [Live layers](docs/live-layers.md) · [Live output monitoring](docs/output-monitoring.md) · [Clean recordings](docs/clean-recording.md) · [Slideshow automation](docs/slideshow-automation.md) · [Slideshows](docs/slideshows.md) · [Presenter captions](docs/presenter-captions.md) · [Live caption controls](docs/live-captions.md) · [Backup voice](docs/backup-voice.md) · [Draft recovery](docs/draft-recovery.md) · [Recent scenes](docs/scene-recall.md) · [Slide transitions](docs/slide-transitions.md) · [Switch recording folders](docs/recording-relocation.md) · [Speech compression](docs/speech-compression.md) · [Platform status watch](docs/platform-watch.md) · [Live text](docs/live-text.md) · [Scrolling text](docs/scrolling-text.md) · [Catalogue updates](docs/catalogue-updates.md) · [Answer sources](docs/answer-sources.md) · [Instant replay](docs/instant-replay.md) · [Live recording bookmarks](docs/recording-bookmarks.md) · [Recording highlights](docs/recording-highlights.md) · [Speech ducking](docs/speech-ducking.md) · [Team scene transfers](docs/team-transfers.md) · [Asset-free layouts](docs/asset-free-layouts.md) · [Three-scene sample](assets/templates/StudioSet.orange-layout) · [Source masks](docs/source-masks.md) · [Live timer controls](docs/live-timers.md) · [Scene timers](docs/scene-timers.md) · [Countdown opener](assets/templates/DawnCountdown.orange-scene) · [Layer motion](docs/layer-motion.md) · [Orange Dawn](assets/templates/OrangeDawn.orange-scene) · [Media fades](docs/media-fades.md) · [Recording timing checks](docs/recording-timing.md) · [Protect a recording segment](docs/rolling-retention.md) · [Split a recording](docs/manual-recording-split.md) · [Recording audio at cuts](docs/recording-boundaries.md) · [End after a playlist](docs/playlist-end.md) · [Preview seeking](docs/media-seek.md) · [Playback ranges](docs/media-trim.md) · [MP4 subtitles](docs/media-subtitles.md) · [Sample SRT](assets/templates/OrangeLive.srt) · [Team booking checks](docs/booking-checks.md) · [Live node transfers](docs/node-transfers.md) · [Playback after recovery](docs/recovery.md) · [Team presenter controls](docs/team-programme.md) · [Model preference](docs/model-dispatch.md) · [Live cards](docs/live-cards.md) · [Audience polls](docs/audience-polls.md) · [Operator replies](docs/operator-replies.md) · [Card decks](docs/card-decks.md) · [Scene cards](docs/scene-cards.md) · [Narration](docs/scene-narration.md) · [Pet Street room](assets/templates/PetStreet.orange-room) · [Cards only](assets/templates/PetStreet.orange-cards) · [Scene overview](docs/scene-overview.md) · [Transition rehearsal](docs/transition-rehearsal.md) · [Color transition playlist](assets/templates/ColorTour.orange-playlist) · [16-effect sample playlist](assets/templates/TransitionTour.orange-playlist) · [Answer replay checks](docs/answer-replay.md) · [Windows 使用指南](packaging/windows/studio.md)

**团队部署前**，先用 `orange-team-server --version` 核对程序，再用 `orange-team-server check-database` 只读检查。0.2.189 开发预览版使用团队数据库版本 27，0.2.188 内测版使用版本 26。请先备份并查看[升级与回退说明](docs/team-upgrades.md)。单人直播不需要团队数据库。

Orange Streaming 是一款用 Rust 开发的通用直播软件。0.2.188 内测版面向 Windows x64，后续计划正式支持 macOS。你可以用本地视频、音乐、窗口画面和图文制作场景，跨场景[复用图层](packaging/windows/studio.md#复用场景中的图层)，在画布上[裁剪来源](packaging/windows/studio.md#在画布上裁剪来源)、[缩放和对齐图层](packaging/windows/studio.md#在画布上缩放和对齐图层)，录制或推送到多个目的地。可在[场景轮播中编排音量](packaging/windows/studio.md#随场素材淡变)，也可在播出时[分别调整推流、录像和监听的素材音量](packaging/windows/studio.md#播出中调整素材音量)。在独立工作台按 [F3 可锁定麦克风和系统声](packaging/windows/studio.md#锁定麦克风和系统声)。独立工作台和 [Windows 房间](packaging/windows/studio.md#在房间中向角色提问)按 F8 提问时，默认先锁定这两路节目输入。团队场次可在[直播中控调节素材音量](packaging/windows/team-service.md#团队素材音量)，也可在[恢复主场景时保持素材静音或淡入](packaging/windows/team-service.md#恢复主场景时选择素材音量)。可从历史场次[复用台词和动作](packaging/windows/studio.md#复用历史节目)，也可在[节目单中编排形象动作](packaging/windows/studio.md#按节目单编排形象动作)。角色出场时可[打招呼、眨眼或提前结束动作](packaging/windows/studio.md#形象动作)。在本机场景中可[录制去掉信息卡、播报字幕和指定图层的净版画面](packaging/windows/studio.md#净版录像)。开播后可[先准备素材位置，确认后跳转播放或暂停](packaging/windows/studio.md#定位播出中的素材)，可[分别调整横竖屏图层，让多层一起淡入淡出](packaging/windows/studio.md#现场图层)，也可[对比推流和录像，分别监听两路混音](packaging/windows/studio.md#对比推流和录像)。可[自动轮播图片或手动翻页](packaging/windows/studio.md#添加图片轮播)，在独立工作台[让图片播完后自动切场](packaging/windows/studio.md#图片播完后切场)。可以用[滚动文字条](packaging/windows/studio.md#添加滚动文字)循环播放公告，也可设置只播一遍。播出时可[更正标题、隐藏或重播公告](packaging/windows/studio.md#播出中更改文字)。角色选答时可[为单条评论指定已审核资料](packaging/windows/studio.md#为单条评论指定资料)。开启回放缓存后按 [F4 保存最近画面](packaging/windows/studio.md#保存即时回放)，也可在录制中按 [F5 标记精彩时刻](packaging/windows/studio.md#录制中标记高光)，回放录像时可以[选取高光片段并另存 MP4](packaging/windows/studio.md#导出高光片段)。真人或角色讲话时可以[自动压低背景音](packaging/windows/studio.md#讲话时自动压低背景音)。团队场景包支持[暂停和断点续传](packaging/windows/studio.md#发布团队场景)。可以[只分享布局](docs/asset-free-layouts.md)，由接收端重新填入本地素材、文案和角色。窗口、显示器、摄像头、图片和视频可以[框选局部遮挡](packaging/windows/studio.md#遮挡来源中的局部区域)。图层支持[关键帧移动、缩放和淡化](packaging/windows/studio.md#图层动效与关键帧)，可直接添加橘色日出暖场示例。可在[画面上显示倒计时和正计时](packaging/windows/studio.md#在画面上显示计时器)，并按归零时刻切场。开播后也可[单独暂停、继续和调整计时器](packaging/windows/studio.md#播出中调整画面计时器)。草稿预览支持[拖动时间轴、输入时间码和按字幕定位](packaging/windows/studio.md#定位草稿中的素材)。视频和音频图层可[选取播放区间](packaging/windows/studio.md#设置素材播放区间)，按选段循环或自动切场，并可单独设置[声音和画面的淡入淡出](packaging/windows/studio.md#素材淡入淡出)。MP4 图层可[添加 SRT 字幕并按暂停画面对齐](packaging/windows/studio.md#为视频添加-srt-字幕)。2D、GLB 和 VRM 虚拟角色既能独立开播，也能作为透明图层加入场景。摄像头和音频设备接入仍在实机验证中。[内测操作指南](packaging/windows/studio.md)

第一次使用请看[一页开播指南](packaging/windows/studio.md#一页开播指南)。已填好推流目标时可选[仅录不推](docs/studio-output.md#已配置平台时仅录像排练)，用实际节目排练和回放，恢复目标后再次检查并确认开播。 Windows 可按房间[加密保存和选择推流目标](docs/studio-output.md#在本房间复用推流目标)，打开房间时不会自动推流。 如果希望从开场前一直录到下播后，可选[先录像，再启用选定的平台](docs/studio-output.md#先录像再启用选定的平台)。

绑定摄像头、窗口或显示器后，可分别查看[预览和节目采集统计](docs/native-capture.md#采集统计与复盘)，下播后在场次中核对中断、恢复及尺寸变化。

试用[人工拟答与资料插播](docs/operator-replies.md)。在独立工作台选择评论后可以手写答复，也能从已审核的商品和知识资料填入话术。角色只在批准后播报，无需本地大模型。没有平台账号时，可[导入宠物街资料](assets/templates/PetStreet.csv)，审核「豆豆的红球」后，用本地录像排练资料插播。

[挑选并排序候选评论](packaging/windows/studio.md#候选评论)，再决定哪些问题上屏或交给主持人。团队中控可[人工拟答并审核播报](packaging/windows/team-service.md#团队人工拟答)，无需模型额度。直播中可以[撤回指定答复并核对停声](packaging/windows/team-service.md#撤回一条团队选答)，下播后可[核对团队选答和播报时间](packaging/windows/team-service.md#团队选答记录)。试用[观众投票](docs/audience-polls.md)。开播后可从已连接的 YouTube、Twitch 评论中统计数字选票，分别确认提问和结果上屏。没有平台账号时，用本地录像和「宠物街示例」模拟投票，手动预览得票领先的场景。

想让节目自动讲解，可以开启[随场朗读](docs/scene-narration.md)。核对轮播时选择要读的卡片，单独确认朗读授权。可使用系统中文语音或已启用的虚拟主持，无需大模型。

试用[宠物街 · 午后散步](docs/scene-cards.md#try-the-room)。在独立工作台用「房间移交」导入[示例房间包](assets/templates/PetStreet.orange-room)，开始本地录像后核对并启动「场景轮播」。四个场景会依次切换，每次切入完成一秒后显示对应信息卡。示例只用一幅静态插画，不读取评论或自动回复。

独立工作台的「录制与推流」现在位于[可调宽度的右栏](docs/studio-output.md#工作台布局)，可同时核对左侧草稿和右侧节目。顶栏显示录像时长和近期有发送进度的目标数。单独暂停或停止录像时，[保留最后一帧对应的声音](packaging/windows/studio.md#录像尾音与独立停止)，推流继续。有限轮播可选择[末项播完后自动下播](packaging/windows/studio.md#轮播结束后自动下播)，每次单独确认。也可设置[本场定时结束](docs/studio-output.md#本场定时结束)，并在播出中重新计时或取消。倒计时转入后台后继续运行。预载下一场景后，可[按倒计时或指定媒体片尾自动切入](docs/studio-output.md#安排下一次自动切场)。需要连续切换时可用[场景轮播](docs/studio-output.md#场景轮播)，逐项设置停留时间或按媒体片尾切换。列表可以[保存到房间](docs/studio-output.md#保存到本房间)，随备份恢复或随房间包移交。

团队中控可以[暂停、继续、跳过台词或指定起播段落](packaging/windows/team-service.md#主持节目单控制)。新节点接管后，先保持安静，选定并确认段落才开始播报。团队服务使用数据库版本 20。迁移或故障接管后，可在团队中控[逐路核验观看画面](packaging/windows/team-service.md#核验接管后的画面)，在执行历史中分别查看发送报告和观看端确认。管理员可[把正在播出的场次迁移到另一台节点](packaging/windows/team-service.md#迁移正在播出的场次)。迁移会重连推流，场景节目接管后先播静音备用或暂停画面。有虚拟主持的排期可以[优先选择具备指定模型的执行端](packaging/windows/team-service.md#优先选择具备指定模型的执行端)。没有匹配进程时按普通条件接单，故障接管不等待模型。运营人员可在提交前[检查排期条件](packaging/windows/team-service.md#提交前检查排期条件)，核对时段、并发、预计预留、场景和每个执行端的采集、音色与可选模型状态。升级前请备份数据库与线路配置，统一更新团队服务、工作台和节点。可[导出整场逐分钟发送质量并离线核对](packaging/windows/team-service.md#逐目标发送质量与整场导出)。通过[媒体进程资源记录](docs/endurance.md#媒体进程资源记录)，按场次和执行代次查看内存与 CPU 变化。直播中控会提示异常计量，场次账单可按执行节点和代次追溯。可在「用量与账单」或用 `orange-team-server verify-usage` [核对本机 CSV](packaging/windows/team-service.md#核对本机账单)。 Windows 还可在工作台和执行记录中查看 [GPU 内存预算](docs/endurance.md#gpu-内存段与预算)。

在总览或独立场景制作打开「关于与许可」，可查看内置角色署名，按名称、版本或许可搜索随包组件。[组件清单与复核](docs/release-notices.md)

默认内测安装包与播出节点包未签名。签名构建和整包验证见[发行签名说明](docs/release-signing.md)。

第一次使用可从直播间总览或独立场景制作打开[本机试录 10 秒](docs/scene-studio.md#第一次试录)。用测试图和提示音检查录制、画面预览及音画同步，无需接入设备或账号。

录完可从场次记录直接[回放 MP4](docs/studio-output.md#回放已结束场次)，暂停、定位、试听或将本软件的 FLV 另存为可回放的 MP4 副本。无需安装外部播放器。

升级前从 Windows 开始菜单打开「Orange Streaming 资料管理」，或在总览和独立工作台中点「资料管理」。保存草稿、结束全部播出并关闭工作台后，创建并校验本机私有备份。图形界面还原时会单独保留原件。命令行还原仍要求目标目录不存在。[备份、还原与版本回退](packaging/windows/studio.md#备份还原与版本回退) 校验后可以[预览备份内容并复制摘要](packaging/windows/studio.md#还原前核对内容)。请另行保管录像文件。

本地节目可在直播中[切换麦克风或系统声音](packaging/windows/studio.md#切换播出音频设备)，无需停播。新设备不可用时保留原输入。麦克风和系统声音各自校正采集时钟，直播中可查看缓冲和校正量。「音频共享自检」可在没有实体设备时验证快慢两种模拟声卡的混音结果。[使用方法与限制](docs/sound-desk.md#音频输入时钟)

独立工作台可以[管理多个本机房间](docs/scene-studio.md#本机多房间)。场景、主持人节目单、视频规格和历史按房间分开。开播时可用新窗口打开另一间房。

独立工作台已支持[外部 RTMP 接流](docs/studio-output.md#外部-rtmp-接流)。本机上游编码器可直接接入、录像和多路转推，不依赖角色或模型。上游切换横竖画幅后可在同一场次重连。

独立工作台的虚拟主持支持[按住 F8 提问](docs/studio-output.md#中文语音提问)。开播前可以选择并预热本机模型，角色讲解时按住提问会先打断讲解。默认先校对转写。可为本场开启松键自动提问，回答仍遵循审核设置。主持人的连续问答可以清空记忆，[观众选答](docs/studio-output.md#连续问答与观众选答)独立生成并等待审核。普通场景和外部转推无需配置语言组件。

## 从独立窗口录制和推流

Windows 选择「独立场景制作 → 录制与推流」，也可运行 `orange-streaming.exe --scene-studio --output`。选好场景、录像目录或推流目标后先检查设置，再确认开始。无需账号即可单独录制 MP4 或 FLV。每个推流目标可单独选择横屏或竖屏，播出中可以[预载下一场景](docs/studio-output.md#预载下一场景)、切场、启用静音备用或另录一个已有画幅。关闭窗口时可选结束本场，或明确授权[后台继续并稍后接回](docs/studio-output.md#后台继续和接回)。独立房间打不开时可用[资料管理紧急遮挡和下播](docs/studio-output.md#草稿无法打开时管理后台播出)。[使用与复验](docs/studio-output.md)

播出期间打开「录制与推流 → 节目监看」，可切换已启用的横竖屏，查看媒体进程送出的编码前画面和共享采集状态。戴好耳机后可[开启节目监听](docs/sound-desk.md#独立工作台节目监听)，单独控制本机音量和静音。草稿与节目可以使用同一个采集进程，撤销预览绑定不会断开仍在使用该来源的节目。窗口自检也会验证预览断开、后台继续取帧和重新接入。[采集与验证](docs/native-capture.md)

## 独立制作场景

Windows 顶栏点击「独立场景制作」，可在独立草稿里编辑横竖屏、文字、图像与角色，导出后再交给直播房间。未绑定摄像头或缺少角色的场景可以作为模板传送。目标电脑必须重新绑定设备和确认角色版本。macOS 开发路径已经接入独立编辑器、角色进程、本地音视频、窗口、显示器、摄像头、麦克风、系统声音和媒体输出。Apple 芯片和 Intel 两个目标均已通过静态检查，尚未完成 Mac 实机运行或直播。[场景交换与 Mac 构建](docs/scene-studio.md)

开播前可在「独立场景制作」点击「窗口采集自检」。程序用自己的色条窗口检查画面移动、缩放和采集释放。取消选择会丢弃尚未返回的设备列表，「解除全部预览绑定」可清空当前编辑器内各场景的绑定。直播间正在播出的来源需另外切换或停止。[窗口自检与采集权限](docs/native-capture.md)

打开「独立场景制作 → 调音台」，可以用麦克风、系统声音和素材预演混音，查看推流、录制和监听三路电平，试录最多 10 秒并保存 WAV。也可在不连接真实设备的情况下，用 `orange-streaming.exe --scene-studio --mix-demo` 直接开始双测试音演练。默认关闭硬件采集和试听。[调音台与混音试录](docs/sound-desk.md)

## 从直播间总览开始

打开工作台，在「总览」选择房间，进入「直播中控」。开发版提供「场景制作」和「测试信号」，可在连接设备前排版、预览和检查推流链路。

| 节目源 | 适用场景 | 开播步骤 |
|---|---|---|
| [场景制作](docs/progress.md) | 用窗口、显示器、透明 PNG、JPEG、中文文字、色块和测试信号建场景，横竖屏独立排版。场景包可移交给其他工作台。 | 选择「全屏测试」或「画中画」，编辑图层并配置目的地，点「开始场景直播」。直播中先编辑预览，再点「切到直播」同步切换两路。 |
| [外部节目](#外部节目转推) | 用 OBS 等软件制作真人、游戏或屏幕演示节目。工作台接收本机 RTMP 输入，保留输入画幅，无需选角或配置 AI 模型。 | 填写一至两个 RTMP/RTMPS 目的地，点击「启动接收与转推」，再从制作软件推送 H.264/AAC 节目。 |
| [虚拟角色](#角色直播) | 使用 2D 图层形象、Blender GLB 动物或 VRM 1.0 人形。支持中文语音问答、字幕、商品讲解及横竖屏同时输出。 | 在「角色排练」选好形象并试听，回到「直播中控」选择「虚拟角色」，配置目的地和画幅，点击「开始角色直播」。 |
| [测试信号](docs/progress.md) | 无需摄像头、角色或模型。用彩条、移动标记和每秒闪白检查画面，提示音默认关闭。 | 选择横屏或竖屏即可静音预览。需要实际发送时，核对各目的地和画幅，再点「开始推送测试信号」。 |

开播后可以分别查看、停推和恢复各路输出，并在「场次记录」中复盘。团队工作台还支持协作制稿、定时开停播、节点维护与故障接管、远程插播与审核，以及按房间和场次对账。

## 设置视频输出

在本机节目启动前展开「分辨率、帧率与编码器」。可选 540p、720p 或 1080p，25 或 30 fps，目标码率为 500–12000 kbps。横竖屏分别排版，竖屏自动交换宽高。每个本机房间独立保存设置。默认仍为 720p、25 fps、2500 kbps。开播后中控显示本场规格、实测帧率和各目标的发送速率。

房间和独立工作台均可「读取编码器」。Windows 设备支持时，可选择带「硬件 · 」前缀的 H.264 编码器。预检会用全部选定画幅同时试编码。硬件编码卡顿或报错时，只暂停受影响画幅的发送，等新关键帧恢复。[故障验证](docs/endurance.md#单个画幅编码中断)更改后先用「开播前检查」试编码，再用「仅录制」核对效果。视频目标码率不是带宽上限，复杂画面可能明显超过较低的目标值。[实测记录](docs/progress.md)

## 开播前检查与直播质量

在直播中控准备好来源和输出，点「开播前检查」。软件会在本机核对设置、可用端口和已选设备，预读当前场景素材。选择录像时会在指定目录试写并清理临时文件。本机生成的节目会实际试编码 H.264 和 AAC。检查不会连接直播平台或创建场次，实际启动前会重新核对。可先用「仅录制」验证素材与声音。

开始发送后，各目的地分别显示本机发送码率、帧率、重试次数、漏发帧数和队列积压。平台侧接收、开播状态和观众实际播放仍需单独检查。摄像头、节目麦克风或系统回环曾成功采集后发生中断时，后台会尝试重连原设备。若设备标识改变，请重新选择。窗口和显示器丢失时不会自动改采其他画面。

## 切换直播场景

在「场景制作」里先启动本地录制或推流，然后在预览区准备下一个场景。在播出场景旁选择直接切换、交叉淡化、淡出到黑场或向左、向右擦除。点击「切到直播」或在中控窗口按 F9。转场时长可在 120–2000 毫秒间调整，横竖屏和素材声音同步切换。需要立即移除原画面时，请使用直接切换。

## 紧急切换和结束本场

在中控点击「紧急备用画面」或按 F6。本机生成的横竖屏节目会换成[自定义静音备用场景](packaging/windows/studio.md#自定义静音备用场景)或房间预设提示语，推流、录像、监听一起静音。采集和媒体播放继续。中控显示本机输出确认后，可以在遮挡期间切场或[更换正在播出的备用画面](packaging/windows/studio.md#遮挡期间更换备用画面)。核对目标场景、麦克风和混音后，点击「恢复节目」并确认。真人接管与全场静音设置会保留。平台和播放器可能仍有缓存，外部 RTMP 直转请在上游切换。

停止整场和单独停止录像均需二次确认，Esc 可取消。关闭工作台窗口后节目继续运行，重新打开中控即可接管。[故障演练和双路收流证据](docs/progress.md)

## 保护本地录像

在录制设置里选择「磁盘预留空间」，默认 32 MiB。开播前检查会核对剩余容量和目录写入权限。开播后中控显示待写包数、数据量、最慢写入时间和剩余录制时间估计。低于预留值、写满或队列积压超限时停止受影响的录像，推流继续。

如需继续录制，打开「设置并开始本地录制」重新选择可写目录。原写入线程仍在收尾时可以先换目录。新的录制从下一关键帧开始，原来的暂停或停录请求不会作用到新录像。到「场次记录 → 录制与磁盘状态」查看各次尝试的故障和分段。[操作说明](packaging/windows/studio.md) · [模拟慢盘与写满测试](docs/endurance.md)

## 复盘长播与断线

在「场次记录」展开目标下的「按分钟查看发送质量与断线」，查看码率、帧率、队列峰值、漏帧、积压丢包和多次重试的起止时间。恢复以本机重新发送媒体包为准。还需到平台观看端检查实际播放。导出的脱敏诊断按输出代号关联分钟和故障记录。[本机耐久测试与复验](docs/endurance.md)

## 检测音画同步

在「测试信号」勾选同步提示音，选择仅录制 MP4。录满 10 秒后结束，在「场次记录」点击「检测音画同步」。图表会显示提示音相对白条闪现的每次偏差、中位数和绝对偏差 P95。可打开本地测试信号 MP4，默认快检前 120 秒。勾选「检测完整文件」后最多检查单个文件的前 24 小时，按分钟定位异常和缺失时段。每秒一次的信号只能区分小于半秒的偏差。

测量结果只反映录像内的测试信号。摄像头和麦克风可在「回放录像 → 逐帧对齐音画」中[用拍手录像核对](docs/studio-output.md#用拍手录像对齐画面和声音)，分别选取接触帧和波形起音并查看多组偏差。画面先到时在场景中选中对应摄像头、窗口或显示器，增加「画面延迟」。声音先到时在「节目混音」中增加对应音轨的延迟。横竖屏共用采集图层的画面延迟。[校准步骤](packaging/windows/studio.md) · [测量记录](docs/progress.md)

## 绿幕抠像与图层效果

打开「直播中控 → 场景制作 → 添加绿幕示例」，即会追加一个可编辑的「小橘直播间」。选择「视频 #3 → 图层效果」，可关闭抠像查看原始绿幕。示例带无声循环视频、背景和文字，支持横屏与竖屏，不使用摄像头、麦克风、模型或推流账号。也可以单独下载[示例场景包](assets/templates/OrangeLive.orange-scene)导入。

画面图层可以使用绿幕或蓝幕抠像、边缘柔化、去溢色、亮度、对比度、饱和度、镜像、翻转、90° 旋转、圆角和边框。修改预览后可复制效果到另一画幅，裁剪和位置分别保留。直播中点击「切到直播」才更新节目画面。[使用方法](packaging/windows/studio.md) · [实测记录](docs/progress.md)

## 预览和播出共用采集

在同一房间的不同场景里选择同一个窗口、显示器或摄像头彩色视频流，可以独立设置每个图层的大小、裁剪和位置。中控的「与预览共用采集」表示工作台和后台节目正在使用同一个采集实例。关闭预览后，后台节目继续运行。如果结束直播后仍开着本地预览，设备仍在使用中。

Windows 版复用随安装包提供的媒体进程作为采集进程。采集端只向本机订阅者发送最新画面。摄像头共享读取的上限为 1920 px 宽、30 fps，每个图层可分别限宽和限帧。麦克风与系统声音独立控制。[窗口实测与限制](docs/progress.md)

## 采集来源中断保护

选中关键窗口、显示器或摄像头图层，勾选「来源中断时整场切备用并静音」。一处受保护图层在输出画幅中缺帧，所有画幅都会显示备用画面，推流、录像和监听同步静音。默认不勾选，单个来源缺失时保留其他图层和声音。窗口隐藏、最小化或调整大小也可能造成缺帧。

在中控查看中断的图层编号，等待所选来源恢复或在备用画面下切换场景。核对目标画面和声音后，手动恢复节目。保护设置随场景包保存，本机采集绑定始终需要重新选择。[操作说明](packaging/windows/studio.md)

## 在场景里加入虚拟讲解员

在「角色排练」选好形象，回到「直播中控 → 场景制作」添加背景，再点「+ 虚拟形象」。分别调整横竖屏的位置、大小和裁剪，勾选「预览口型（静音）」检查效果。需要角色出场后自动讲解时，在启动前勾选自动播报。普通场景无需配置 AI。

开播前准备好含角色的场景，本场使用同一个角色版本。可以先播纯视频，再切到有角色的场景插播讲解。切回无角色场景会取消手动播报。导出场景时只保存角色版本标识和布局，接收方需要另备同一版本的角色。[混播实测和限制](docs/progress.md)

## 真人接管

本机整屏角色节目或已预留角色的场景节目开播后，在直播中控点击「真人接管」或按 F7。看到「真人已接管」后，角色不再说话，当前插播或问答已取消，节目单停在当前进度。可以继续切场和控制素材。切换场景或重开中控不会解除接管，点击「交还角色」才恢复主持。已取消的回答不会补播。

接管不改变麦克风和其他混音设置。若要真人接话，开播前请先在「节目混音」选择麦克风，接话前核对输入、输出电平与静音状态。交还后麦克风仍按当前设置工作。[操作说明](packaging/windows/studio.md) · [复验记录](docs/progress.md)

## 视频和音乐

在「直播中控 → 场景制作」点「+ 视频 / 音乐」，选择 MP4 视频或 WAV、MP3、M4A 音乐。预览区静音，开播或直接切换后从头播放。使用渐变转场时，两个场景中相同且循环设置一致的在播素材会延续进度。直播中用「播出素材」一栏暂停、继续、重播、调整音量或切换循环。隐藏视频图层时原声仍会播放，如需同时关闭声音请勾选「素材静音」。

在「独立场景制作」里可点击「试听素材」使用系统默认输出。仅送入监听的轨道参与试听，初始音量 40%。若在别处直播并采集系统音频，试听声音可能进入节目。编辑器底部可检测本软件测试信号 MP4 的音画偏差。

Windows 使用 Media Foundation 解码，Mac 开发版接入 AVFoundation，实际支持的编码取决于本机解码器。[媒体测试和校准片](docs/native-media.md)。带音视频的场景包会包含原文件及其元数据，包括静音或隐藏的内容。移交前请核对素材。[操作与限制](packaging/windows/studio.md) · [复验记录](docs/progress.md)

## 本地录制

在「直播中控 → 输出方式」选择「仅录制」「仅推流」或「推流并录制」。第一次试用可选「测试信号 → 仅录制」，指定录像目录、格式和横竖画幅，点「开始仅录制」。无需填写推流地址，也不会向已保存的直播目标发送节目。默认格式为 FLV，也可以选择分片 MP4。两种格式直接使用 H.264 与 AAC 数据，录制不依赖外部转码软件。

直播中可展开「设置并开始本地录制」，选择正在生成的画幅。外部 RTMP 输入需包含 H.264 视频和 AAC 音频，录像沿用输入画幅。暂停会结束当前分段，恢复后从新的关键帧开始。关闭桌面窗口后，后台节目和录像继续运行，重新打开中控可接管。[录制限制与复验方法](docs/progress.md)

**默认保留所有录像。** 只有显式勾选滚动保留时，才会在本次录制中永久删除超过数量的旧分段。此操作不进入回收站。停止后重新开始会恢复默认设置。

结束直播后，可[检查整场录像](packaging/windows/studio.md#检查整场录像)，筛选存在时间戳异常或音频提前结束的分段，定位到 MP4 中对应的画面和波形。

如果录制中断，在「场次记录」选中已结束的场次，点击「检查结构与时间戳」或「另存恢复副本」。恢复时保留原文件，只复制完整片段，并为 MP4 重建时长和关键帧索引。文件移动后仍可手动选择。请回放副本核对实际画面和声音。[操作步骤](packaging/windows/studio.md)

## 采集窗口与显示器

进入「场景制作」后点击「+ 窗口 → 选择窗口」或「+ 显示器 → 选择显示器」。选中具体来源后开始本地预览。显示器模式包含整块屏幕上的通知和其他窗口，演示单个应用建议用窗口模式。保存和移交的场景只保留图层布局，需要在目标工作台重新选择来源。直播中关闭桌面工作台不会停止后台采集，请在中控结束本场。

## 摄像头与节目混音（内测）

「场景制作 → + 摄像头 → 选择摄像头」只在选定具体视频流后打开预览。窗口、显示器和摄像头图层均只采集画面。摄像头取帧上限、选择来源、录制和设备权限见[操作指南](packaging/windows/studio.md)。

如需声音，在本机节目开播之前展开「节目混音 · 麦克风与系统声音」。两路采集默认关闭，选择设备后才在本场启动时开启。系统声音会包含所选播放设备上的其他应用和通知。仅用于向 AI 提问的声音请不要加入节目。直播中可应用各路音量、静音、全场静音或停止本场设备采集。外部 RTMP 直转保留原音轨。

场景混音可分别调节「素材与测试音」「角色语音」「麦克风」「系统声音」。需要边讲解边播放音乐时，勾选「讲话时自动压低素材音量」，再点「应用混音」。麦克风或角色声音达到阈值后，素材音量自动降至原来的 25%，安静后缓慢恢复。此选项默认关闭。系统声音不受自动压低影响。

「降噪、限幅与音画同步」可减弱麦克风的低频振动和说话间隙的底噪，限制编码前的混音峰值。若声音早于画面，可将对应音轨延后 0–1000 毫秒。四路分别设置，处理默认关闭。角色语音调整从下一轮播报或节目段开始生效。建议先用「仅录制」核对效果。

当前阶段以合成信号和 Windows 图像缓冲区验证主要逻辑。实际设备、驱动、权限和长播结果请查阅[开发进度](docs/progress.md)。[长期开发目标](docs/roadmap.md)和[采集验收计划](docs/scenes.md)列出了后续安排。

## 分别选择推流、录像和监听的声音

在「节目混音 → 音频路由 · 推流、录像与监听」按列选择来源。直播中改完点「应用混音」。例如，想给观众播放音乐，但只在本地保存讲解声音，可以在音乐图层取消「送入录像」，保留其他素材的录制选项。单个素材的声音还要经过节目混音中「素材与测试音」一行。各平台共用推流列，录像保存一条独立的单声道混音。调整这些选项不会关闭设备，也不会隐藏字幕或画面。

## 本机节目监听

在 Windows 旧房间的「角色排练 → 排练监听设备与音量」选择输出设备并试听。开播后点击「直播中控 → 开启节目监听」，默认听到监听列选中的声音，也可切换至推流或录像混音，同时查看跟随设备播放位置的横屏或竖屏画面。「只听麦克风」等按钮只改变监听列，调音时可用来单独检查一个来源。耳机或扬声器、监听音量和静音设置按房间保存。监听列连接中断时会尝试重新连接当前场次，推流和录像混音需手动重新开启，关闭监听或离开中控后，节目继续推流。[操作说明](packaging/windows/studio.md)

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

## 在团队工作台发布场景

在本地「直播中控 → 场景制作」导出场景包。打开团队房间，在「团队场景库」中选择文件，确认场景名和素材后发布。团队成员可下载版本，管理员和运营可为房间选择主场景和静音备用场景。已有排期保留提交时的版本。节点启动时校验素材，普通场景无需角色或 AI，带虚拟形象的场景还需要对应的角色版本。

场景排期开播后，在团队直播中控点击「切到静音备用场景」。没有备用素材时可切到内置暂停画面。主场景在后台继续播放，恢复前请核对进度和声音，再点击「恢复主场景…」并确认。节点故障接管时也会先静音，主场景准备就绪后由运营确认恢复。

Windows 节点可使用 `cargo xtask package-node` 独立打包。ZIP 包含服务、媒体进程、角色进程、部署说明、示例配置和校验清单。首次升级前请备份数据库，统一更新服务与播出节点。需要实时采集的团队场景须由每个播出节点在本机独立绑定。默认从静音备用开始，失去来源时自动保护。[节点授权与复验](docs/team-scenes.md)[部署说明](packaging/windows/team-service.md) · [团队场景测试](docs/team-scenes.md)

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

桌面中控提供 YouTube Live、Twitch、哔哩哔哩、抖音和自定义目标配置。独立工作台和 [Windows 房间中控](packaging/windows/studio.md#在房间中处理观众评论)可同时接入本人授权的 YouTube 和 Twitch 聊天室，分目标查询开播状态，合并筛选评论并生成待审回答。两者都已通过本机模拟接口验证，仍待真实频道试播。YouTube 另有频道所有者 OAuth 只读采集器，可把观众问题送入团队场次的待选队列。运营选答沿用本场商品资料、模型额度和人工审核。采集器用分页游标恢复读取，处理重复、删除标记、禁言、限流和授权失效。安装包中附有各平台能力矩阵与授权步骤。[平台配置与频道授权指南](packaging/windows/platforms.md)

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

## 移交已有房间

旧 Windows 房间可导出[房间包](docs/scene-studio.md#房间移交)。在独立工作台导入后，可继续编辑全部场景、素材、主持内容和节目单。导入会创建新房间，原房间和账号保留在来源电脑。Mac 端仍需原生往返验证。

## 团队工作台

Windows 独立场景制作和 Mac 开发版可从顶栏打开[团队工作台](docs/scene-studio.md#在独立工作台使用团队房间)，将团队房间的主场景、备用画面、角色和节目草稿取回到新的本机房间排练。Mac 实机验证仍待完成。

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

在“直播中控”选“虚拟角色”，为每个目的地选择“横屏 16:9”或“竖屏 9:16”。开播后可切换监看对应构图，在“场次记录”查看各目标当场使用的画幅。旧房间沿用横屏。OBS 或 Unity 提供的外部 RTMP 节目保留输入画幅。

在“节目编排”中勾选“画面显示播报字幕和商品段标题”，可[分别预览与设置横竖屏字幕](packaging/windows/studio.md#设置播报字幕与商品标题)。默认居中单行，左右各留 10%，底部留 13%。可切换双行、调整字号和配色，或只在横屏显示商品标题。字幕按语音采样进度估算分页，会给信息卡让位。停播旧句、真人接管、暂停节目或进入备用画面时，对应字幕随节目撤下。

设置下文的 `FFMPEG_BIN` 和 `ORANGE_TEST_PROGRAM_WORKER` 后，可复验：

```powershell
cargo test --locked -p orange-media-worker --test interop landscape_and_portrait_keep_the_same_spoken_programme -- --ignored --nocapture
cargo test --locked -p orange-media-worker --test interop frozen_loop_pauses -- --ignored --nocapture
```

2026-12-02 的本机短测使用三路独立 RTMP 接收器。2D 鸭的两个横屏、一个竖屏各解出 385 个视频包和 719 个音频包。按节目时间对齐后，各路 AAC 负载散列一致，两路横屏 H.264 散列一致；竖屏分辨率实测为 720×1280。三路首次开口和首段语音落在同一 40 ms 帧窗口，打断后均恢复静音。独立的 3D 狐狸节目单短测中，横竖屏各收到 256 个视频包与 478 个音频包，收流画面像素验证了商品段字幕和标题在播报时出现、暂停后消失。两场运行期间按秒统计的渲染帧率均值分别约 25.05 和 25.02 fps。Windows 当前用户从 0.1.7 升级、卸载与重装 0.1.8 均已验证。正式容量、长播和平台观看端仍待实测。

## 节目单、资料和人工审核

在房间顶部打开“节目单”。可从示例开始，也可逐段添加开场、讲解、商品、互动或收尾，调整顺序，试听后保存。循环模式下，房间的独立开场词只播一次，之后循环节目单中的段落。只有配置了节目段落的房间才显示排程控制。0.1.6 房间默认保留原有开场词行为。

在直播中控可以暂停、恢复、跳过或定位到指定段落。暂停和“接续当前段”保留已编码的 PCM 采样位置。“进入下一段”会在人工语音接管时跳过已开始的段落。紧急打断会暂挂节目，按“恢复”或开始新的人工回合后可继续。可配置插播首次出声前的等待上限。重复的节目控制请求复用原确认，过期的位置版本会被拒绝。

已有资料可[导出更新表并按编号核对变更](packaging/windows/studio.md#批量更新商品和知识)，逐条决定审核状态和要替换的节目段落。首次添加资料时，在“商品与知识”中保存 CSV 模板，填写后导入。六列表头为 `编号,类型,名称,别名,事实,话术`。支持 UTF-8、带引号的逗号和多行字段；重复编号或无效行会使整批导入失败。导入的记录先进入待审核状态，审核后可将话术加入节目单。名称、别名和编号用于在当前房间挑选最多三条相关事实，简短追问可以沿用上一轮明确提到的商品。匹配到的编号显示在工作台中。是否答对仍应以实际资料和播出结果核对。

如果勾选“本场模型回答须人工确认后播出”，完整回答先到中控草稿区，运营人员可编辑后批准或丢弃。待审核阶段不会合成该草稿的语音，其他节目段落可继续播出。审批绑定场次与回合，过期草稿无法播出；此模式包含人工等待，不计入自动问答的首音频时延目标。

开播时冻结角色、台词顺序、循环与插播规则、回答审核模式和已审核资料。场次记录可以查看冻结内容并用其新建房间，创建的副本不包含旧平台凭据。脱敏诊断省略台词、资料正文、模型草稿和回答正文。

在已配置 `FFMPEG_BIN` 和 `ORANGE_TEST_PROGRAM_WORKER` 的本机测试环境，用 `cargo test -p orange-media-worker --test interop frozen_loop_pauses -- --ignored --nocapture` 验证节目单。0.1.7 的双路测试各收到 254 个连续视频包和 474 个音频包，解码音频证实暂停期间静音、插播有声，插播结束后从原讲解段第 19,200 个采样点接续。测试还核对了循环边界、跳段、重复控制请求、冻结版本和诊断脱敏。

在原生双路验证中设置 `ORANGE_TEST_GROUNDED=1`、`ORANGE_TEST_REVIEW=1` 和 `ORANGE_TEST_NATIVE_MODEL` 可测试资料匹配和人工审稿，建议使用文字测试输入。开发机上的 gemma4:26b 根据虚构商品的别名找到正确资料，连续回答了封签词和杯身颜色。两个接收端在等待审批窗口均解码出静音，批准后播出了编辑过的两段回答，另一条被拒绝的草稿没有进入播报。

## 直播间和场次

用顶部的“新建房间”创建独立草稿。房间名、开场词、角色版本、目的地和本机接流地址各自保存。升级前的示例房间沿用原有配置和端口。切换房间或关闭桌面窗口会清理本地排练输入，后台正在发送的节目继续运行。“总览”显示各房间当前场次、运行时长、发送路数及重试路数。

开播时锁定本场的标题、草稿版本、节目源、开场词和目的地。桌面发出的下播、插播和单路启停操作携带场次身份。一间房只允许一个活跃场次。受工作台管理的场次对相同的规范化服务器地址和完整推流码进行排他登记，另一个房间若使用相同目标会得到提示。

进入“场次记录”，点击某一场可查看开播配置、每个目标的主机、实际发送的媒体负载字节、发送时长、重试次数及最近 200 条事件。导出的 JSONL v2 包括完整事件、每路发送质量、分段统计与观看核验结果。文件用代号关联各路输出，省略服务器地址、证书指纹、录像路径、请求标识、台词和密钥。场次编号、房间编号与时间仍会写入，分享前请核对。没有观看记录时标注为未核验。

历史由持有本场操作系统文件锁的媒体进程写入 SQLite，桌面窗口可以断开再接管。若进程意外消失，打开总览、历史或开始新场次时会核对文件锁，释放失效的目的地占用，并以最后一次持久化心跳标记异常结束。数据目录为当前用户的 `%LOCALAPPDATA%\Orange Streaming`。

## 桌面排练

1. 安装 MSI，从开始菜单打开 Orange Streaming。在“总览”中找到房间，点击“角色排练”。编辑开场词后点击“播报开场词”。需在 Windows 中装有简体中文语音和可用的音频输出设备。
2. 在本机启动已有的 Ollama 服务并准备中文模型。点击“连接本机 Ollama”，选择模型，再输入问题并点击“发送并播报”。应用连接本机回环地址的 11434 端口，会列出本地模型；默认不访问远程推理服务。
3. 等角色说完后再追问，应用携带当前会话最近六个已完整播出的问答。点击“打断”取消正在生成或播报的回答，迟到事件会被丢弃。当前版本的会话记忆随窗口关闭而清空，房间草稿保存在磁盘。

## 中文按键说话

独立工作台可以在开播前[调整本机推理线程数](docs/studio-output.md#调整本机问答速度)，预热后分别检查转写、首句、合成和播出等待。实际表现请以本机模型、音色和直播负载下的测试为准。

在独立工作台或 [Windows 房间的「直播问答」](packaging/windows/studio.md#在房间中向角色提问)中，先选择提问麦克风。按住 F8 或「按住提问」，等输入电平出现再说话。默认先锁定节目麦克风和系统声。松开后先校对转写，也可主动开启自动提问。每次最多 30 秒，按 Esc 或失焦会取消本轮。已生效的静音锁需逐路解除。

角色排练页的「角色对话」仍使用「按住说话」和 F8。排练时配置模型后默认自动提交，勾选「先校对转写再发送」可改为手动发送。

原生直播问答会按标点切分模型返回的文字。第一句可以先合成并播出，后续语音片段在后台准备，最多缓存两个待播片段。同一场内被打断的回答仅把已完整送入编码器的分句写入后续对话上下文。

采集使用 Windows WASAPI，系统语音识别引擎在应用进程内从 16 kHz 单声道内存音频进行听写。操作员的麦克风音频只用于识别，不写入节目音轨或录音文件。需要 Windows 中的简体中文桌面语音识别引擎、可用的输入设备和桌面应用麦克风权限。设备被拔出或无法识别时仍可打字提问。

### 0.1.5 识别与响应基线

2026-12-02 在开发机上用 10 个中文测试句分别合成清晰、低电平和 18 dB 信噪比样本。30 段音频均返回转写，识别耗时 P50 为 197 ms，P95 为 346 ms。清晰、低电平和加噪三组字面字符错误率依次为 11.8%、11.8%、27.6%。评测忽略标点与空格，中文数字转写成阿拉伯数字也计作文本差异。实机枚举到一个 48 kHz、双声道 F32 输入端点；本次测试没有录制环境声音。

下面是早期版本的基线数据，最新的松键试验与原生推流测试见[独立工作台松键复验](docs/studio-output.md#独立工作台松键复验)。每行均为 gemma4:26b 预热后的 30 个独立回合。语音输入使用内存测试音频，计时从输入结束开始，包含重采样、识别、生成、合成及本机节目首个可闻 PCM 块送入编码器的时间。打断从控制请求确认测到首个被编码的静音块。测试使用正在播出的本机 RTMP 接收端。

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

## Windows 免安装运行

在项目根目录用 PowerShell 运行以下命令。已具备 Rust 和 Windows 构建环境时，生成免安装目录无需 WiX。

```powershell
cargo xtask package-portable
cargo xtask verify-portable .\target\portable-0.2.189
.\target\portable-0.2.189\orange-streaming.exe --scene-studio --output
```

安装后可从开始菜单直接打开「Orange Streaming 独立工作台」。启动直播间总览时省略两个参数。保留整个目录，版本号见 `Cargo.toml`。同名目录已存在时打包命令不会覆盖。不同版本默认使用同一份本机资料，试用新版前先备份，避免同时编辑同一房间。

Windows 的各个打包命令在 `target/packaging` 中共用编译缓存，保留 `target/release` 和已有的版本目录。请从免安装目录或已安装的程序启动工作台。直接运行 `cargo build --release` 仍会更新 `target/release`，应先关闭从该处启动的程序。使用自定义 `CARGO_TARGET_DIR` 时，将上述 `target` 替换为实际目标目录。

## Windows 测试安装包

构建机使用 WiX 4.0.6 和 .NET SDK。以下命令生成当前用户范围的测试 MSI：

```powershell
dotnet tool install --tool-path .\target\packaging-tools wix --version 4.0.6 --allow-roll-forward
cargo xtask package-windows
```

打包命令使用同一 Cargo 工作区生成的桌面端、角色进程、媒体进程、团队服务和安装检查 DLL，输出 `target/installer/OrangeStreaming-<版本>-x64.msi` 及同名 SHA-256 校验文件。安装程序注册开始菜单入口，程序文件位于当前用户的 Programs 目录。项目数据库独立于安装目录，卸载程序保留房间草稿。升级前请先结束所有输出。检测到正在使用安装目录中的程序时，[安装程序会停止并提示稍后重试](packaging/windows/studio.md#安装程序提示正在使用)。

0.1.5 已在开发机完成真实的当前用户 MSI 安装验收：从 0.1.4 升级，核对三个程序的安装文件哈希，卸载、重装并再次启动，在隔离用户资料中保留了自定义中文开场词。该测试覆盖含中文和空格的自定义程序目录，卸载后核验了注册状态、开始菜单项和程序文件。干净 Windows 镜像上的发布验收另行进行。

下列测试会实际修改当前用户的安装注册与开始菜单，仅在专用测试会话使用。它要求显式设置 `ORANGE_TEST_PER_USER_INSTALL=1`，并将 `ORANGE_TEST_MSI_PREVIOUS`、`ORANGE_TEST_MSI_CURRENT` 指向带配套校验和的相邻版本安装包。发现既有安装或快捷方式时会退出。

```powershell
cargo test --locked -p xtask --test windows_msi per_user_install_upgrade_and_reinstall -- --ignored --exact --nocapture --test-threads=1
```

## 角色直播

1. 在“角色排练”选好角色，编辑开场词。打开“直播中控”，选择“虚拟角色”，填写获授权的目的地服务器和推流码，然后点击“开始角色直播”。至少一路开始发送后，后台会合成开场词并播出。
2. 中控显示实际节目编码前的缩略画面、节目时长及逐路状态。可输入插播词或打断当前回答；直播问答框可指定本机已有的 Ollama 模型。已完整送入节目编码的最近六轮问答供下一轮参考。模型、声音与推流都由后台任务执行，关闭工作台窗口后继续工作；重新打开中控可以查看并结束原场次。
3. 本机媒体进程按 48 kHz 音频时钟向角色进程请求同一姿态的各个构图。同一画幅的推流目标共用 H.264 编码，净版录像与推流同画幅时会增加一路录像编码。推流目标共用一条 48 kHz 单声道 AAC 音轨。整屏角色渲染器断开时停止当前语音、切换备用画面，并尝试重启渲染器。本机中控可按需开启节目监听，远端团队缩略预览保持静音。

编码通过 Rust 调用 Windows Media Foundation 的 H.264 和 AAC 组件，支持可选的异步硬件视频编码。系统需具备相应媒体功能，安装包携带自研工作进程，中文语音使用系统已安装的声音。测试时 FFmpeg 作为独立收流与解码工具。[微软 H.264 编码器说明](https://learn.microsoft.com/en-us/windows/win32/medfound/h-264-video-encoder) · [微软 AAC 编码器说明](https://learn.microsoft.com/en-us/windows/win32/medfound/aac-encoder)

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
