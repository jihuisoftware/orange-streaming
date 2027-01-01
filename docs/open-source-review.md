# 通用直播软件开源项目调研

2026-12-19 · 对照 Orange Streaming 0.1.20 工作区。调研范围包括项目源码、官方设计文档、发布记录及两个本地参考仓库。未在本机运行这些上游项目，也未进行横向性能测试。本文提出设计与验收建议，未引入新依赖或复制上游实现。

## 哪些经验能直接改变开发计划

| 参考项目与一手资料 | 值得借鉴的做法 | 对 Orange Streaming 的决定 |
|---|---|---|
| OBS Studio 的[场景对象](https://docs.obsproject.com/reference-scenes)、[来源与监听](https://docs.obsproject.com/reference-sources)、[输出](https://docs.obsproject.com/reference-outputs) | 来源可以加入场景成为可变换的图层。显示在预览中、进入节目、输出到哪些音轨和是否监听都有独立控制。 | 摄像头只打开一次。横竖屏和不同场景各自保存裁剪与位置。预览素材不会自动送入节目音轨。录制与推流可以单独启停。 |
| CasparCG 的 [AMCP 播出协议](https://www.casparcg.com/docs/wiki/protocols/amcp-protocol) | 用 LOADBG 预装下一段内容，再用 PLAY 切到前台。 | 第一个场景版本就做预加载、就绪、切出和失败保留原画面。淡入淡出等效果排在切换可靠性之后。 |
| Smelter 的[输入时序](https://www.smelter.dev/fundamentals/glossary)、[定时更新](https://smelter.dev/http-api/routes)与[超时回退](https://smelter.dev/deployment/configuration) | 实时输入可以迟到，要求等齐输入会阻塞输出。画面和混音可按节目时间更新。 | 将切换绑定到同一节目时刻。直播中缺失的输入单独降级，避免某个角色或设备卡住整个直播间。 |
| GStreamer 的[时钟同步](https://gstreamer.freedesktop.org/documentation/application-development/advanced/clocks.html)、[分流](https://gstreamer.freedesktop.org/documentation/coreelements/tee.html)与[队列](https://gstreamer.freedesktop.org/documentation/coreelements/queue.html) | 管线共享时间基准。分支需要独立调度，有限队列满时默认仍可能阻塞。 | 为预览、录制和每路推流分别设容量、超时和处理策略。预览可舍弃旧帧，录像写入落后时告警并结束受影响分段，推流按关键帧恢复。 |
| Rust 采集库 [XCap](https://github.com/nashaofu/xcap) 的[平台模块](https://github.com/nashaofu/xcap/blob/master/src/lib.rs)及 OBS 的 [Mac 采集入口](https://github.com/obsproject/obs-studio/blob/master/plugins/mac-capture/plugin-main.c) | XCap 分平台实现采集，Windows 和 macOS 的录像队列默认保留最新一帧。其 README 仍把录像标为开发中。OBS 会检测可用采集能力。 | 第一阶段就用测试源验证来源接口。第二阶段安排 Mac 和 Windows 小规模采集对照，实测权限、缩放、帧时间和资源占用，再决定是否选用 XCap。 |
| Cap 的 [0.5.9 修复记录](https://github.com/CapSoftware/Cap/releases/tag/cap-v0.5.9) | 采集设备短暂停顿后集中送帧，可能产生重复时间戳。暂停恢复和磁盘空间也曾影响录像完整性。 | 不等长播才测这些异常。给录制器注入停顿、重复时间戳、反复暂停、暂停时停止及磁盘写入失败。 |
| MediaMTX 的[录像配置](https://mediamtx.org/docs/references/configuration-file)与 OBS 的[混合 MP4](https://obsproject.com/kb/hybrid-mp4) | MediaMTX 区分写入小片段与完整录像分段。OBS 先按片段写入，正常结束时整理容器。 | 把“每个文件多长”和“异常断录最多损失多少”分开验收。优先验证一种可恢复容器，打断写入后实测能解码到的最后时间点，再扩充格式。 |
| Open-LLM-VTuber 的[对话中断](https://github.com/Open-LLM-VTuber/Open-LLM-VTuber/blob/main/src/open_llm_vtuber/conversations/conversation_handler.py)与 LiveTalking 的[角色语音清理](https://github.com/lipku/LiveTalking/blob/main/avatars/base_avatar.py) | 一个用已听到的回复更新对话，另一个同时清理合成和音频处理队列。 | 延续本项目只记录完整送入编码器的分句。混播时同时撤销该回合待播语音、字幕与口型，用角色独立音轨测打断，真人麦克风和背景音乐可以继续。 |

本地核对的参考版本为 Open-LLM-VTuber `992309c` 和 LiveTalking `27527ec`。后者基于上游 `b3e7490`，含本地多平台推流改动。两个 Python 仓库仅供参考，构建和运行 Orange Streaming 无需本地副本。

编码完成、主播监听和观众实际听到是三个观测点，后两者需要各自的测量。

## 本项目中需要先解决的约束

| 当前代码 | 对新功能的影响 | 先做的验证 |
|---|---|---|
| [媒体配置](../apps/media-worker/src/config.rs)的原生输入必填角色资产，推流目的地不允许为空。[桌面中控](../apps/desktop/src/relay.rs)也按角色与外部两种模式判断。 | 没有自然的位置表达无角色场景和仅录制。 | 把节目来源与输出选择独立建模。旧配置继续可读。外部直转保留原限制。仅录制可零推流目标，空输出不能误报已开播。 |
| [原生主循环](../apps/media-worker/src/native.rs)按画幅从推流目标建编码器，开场词等待发送目标。渲染等待上限 160 ms，渲染失败会切换整幅备用画面和静音。 | 仅录制需要独立画幅和启动条件。25 fps 时一帧预算为 40 ms，等候角色可能连带拖慢其他来源。 | 用录制画幅独立启动节目。让一个模拟来源延迟 160 ms，核对另一路活动画面、麦克风及输出时间戳。保留旧整屏角色模式的备用行为。 |
| [编码器](../apps/media-worker/src/encode.rs)以采样率除以帧率得到音频块长，[监听协议](../crates/program/src/monitor_feed.rs)固定 1,920 个采样。 | 若只把 25 fps 改成 30 fps，监听、语音和编码的块长约定会不一致。 | 以节目采样时刻安排视频帧，音频按需重分块。用 25、30 fps 测试时间换算和累计时长，保持现有监听协议兼容。 |
| [本地监听](../apps/media-worker/src/listen.rs)在发布时生成缩略图，[主循环](../apps/media-worker/src/native.rs)还会生成监看预览。 | 订阅者增加或慢消费可能占用编码时间，实际成本尚待测量。 | 记录单帧合成、缩略图、编码耗时和队列峰值。测试慢预览与慢写盘并发时的健康输出，再决定哪些工作转入后台或复用。 |
| [对话跟踪](../apps/media-worker/src/live_voice.rs)接收主循环传入的整段节目静音标记。 | 加入真人或音乐后，角色已经停止，节目仍有声。旧指标会误判。 | 同时播放麦克风测试音与角色语音，打断角色后验证角色音轨停止、真人声持续、迟到回合不再出现。 |

## 采用边界

继续维护现有 Rust 媒体进程和直转路径。首轮不替换为完整的 OBS、GStreamer 或独立媒体服务器。先用同一组输入比较正确性、稳定性和打包成本。若要直接引入第三方组件，另列具体版本、许可、随包文件、维护状态和替换方案。

执行顺序见[长期开发目标](roadmap.md)，首轮验证见[场景计划](scenes.md)。
