# 独立调音台与混音试录

## 不接设备也能练习

Windows 选择「独立场景制作 → 调音台」，分别点击「测试音 440 Hz」和「测试音 660 Hz」。也可运行 `orange-streaming.exe --scene-studio --mix-demo` 打开双测试音模式。两个信号只进入编辑器的混音预演，不会打开麦克风、读取系统声音或自动播放。

推流、录制和监听三列各有一条混音通路。输出前，推流列用于预演。使用[录制与推流](studio-output.md)确认启动后，节目会使用当时的设备和路由。录制列决定试录文件的内容。监听列决定点「试听混音」后听到什么。新接入的设备和测试音默认只送往推流和录制。每个音视频素材还需要在各自图层上选择去向。

1. 观察两路电平。每个测试音的输入峰值约为 −18.1 dBFS，合并时约为 −12.5 dBFS，监听初始为静音。
2. 在「系统声」一行取消「录制」，保留「麦克风 → 录制」，点击「试录 10 秒」。可提前点击「停止试录」。
3. 点击「保存 WAV…」另存为新文件，或点击「丢弃试录」。文件为 48 kHz、16 位单声道。只录入录制列，不包括试听音量。保存时不会覆盖已有文件。音频数据只在内存中暂存，未保存时关闭窗口会提示。
4. 试录使用 25 fps 的预览时钟，每个声音块为 40 毫秒。重复重绘不会重复写入声音。编辑器卡顿或暂停刷新造成时钟跳变时，超出追赶上限的空档补静音，并显示补入的块数。正式长录请使用「录制与推流」或 Windows 直播中控。
5. 增减输入或切换场景会停止本次试录，已取得的部分可继续另存。切换场景还会断开预览输入。收起调音台不会断开设备。点击「断开预览音频」结束预览设备输入和试听。音频设备选择、演练设置与试录均不写入场景包或房间。

## Compare output levels

Open [mix loudness](mix-loudness.md) to compare the last 400 ms, the last three seconds and the gated estimate for each output. You can start a new rehearsal measurement without interrupting a trial recording.

## Watch for silence

[Watch the stream and recording mixes](silence-watch.md) independently. The media worker checks final peaks on the programme clock. Thresholds apply only to this session and survive detaching the desk. They do not change sends, gain or listening devices.

## Switch between two live mixes

[Store mix A and mix B](mix-memories.md) after the worker applies the settings. Compare the output sends and channel processing before recalling one. Master mute and input locks are separate controls.

## Live input mutes

[Session mute locks](input-mutes.md) apply to the stream, recording and monitor at the same programme block. Use the [Windows controls](../packaging/windows/studio.md#锁定麦克风和系统声) for independent release of the two inputs. The router retains the editable faders and sends. The lock does not disconnect the capture device.

For a short contribution, [release the microphone for up to 5, 15, 30 or 60 seconds](timed-microphone.md). Only the previously selected microphone sends can carry the contribution.

## 播出中调整素材音量

也可在独立工作台[按场景轮播编排素材音量](../packaging/windows/studio.md#随场素材淡变)。本次轮播中手动调整过的通路会保留现场设置。

打开[素材淡变](../packaging/windows/studio.md#播出中调整素材音量)，为推流、录像和监听分别设定音量比例和本次淡变时长。调音台的静音和发送开关仍然有效。

## 试验人声均衡

在「人声三段均衡」中单独调整麦克风或角色语音。双测试音模式下只将麦克风低频调至 −9 dB，试录里的 440 Hz 应稍微减弱，660 Hz 系统声保持原电平。[均衡设置和复验](speech-eq.md)

## 试验人声压缩

在双测试音模式中打开「人声动态压缩」，勾选「麦克风压缩」，选择「麦克风 · 强压」。试录时 440 Hz 测试音应减弱，660 Hz 系统测试音保持原电平。请在未启用讲话压低、限幅和降噪时单独比较。实际角色语音请在本机录像中核对。[操作指南](../packaging/windows/studio.md#人声动态压缩) · [测试方法](speech-compression.md)

## 试验讲话压低

在双测试音模式下，选「讲话时自动压低背景音 → 仅麦克风 → 仅系统声音」，将「降至」设为 40%。从推流列取消麦克风，录制列保留两路。推流列的 660 Hz 测试音应维持原音量，录制列的 660 Hz 会压低 60%，440 Hz 不变。观察触发电平和阈值标线，另存试录后可回放。角色语音需在本机场景播出时测试。详见[操作指南](../packaging/windows/studio.md#讲话时自动压低背景音)和[信号验证](speech-ducking.md#local-regression)。

## 开播前核对声音去向

在独立工作台点「检查本场设置」或在 Windows 房间点「开播前检查」，查看「开场声音去向」。推流、录像、监听分别列出允许通过的音源，包含麦克风、系统声音、测试音、角色发言和媒体图层编号。

- 「未启用」表示本场没有选择这类输出。「没有可送出的声音」表示这列没有能通过当前设置的音源。可按需要保留静音，或者回到调音台检查路由、推子和静音开关。监听列只有在开启本机监听后才可能播放。
- 查看推流和录像是否有差异。仅录像排练使用录像列。恢复推流目标后，请重新检查推流列。选择了系统声音时请核对通知、其他应用和回声风险。
- 媒体文件按原生解码器识别到的音轨、图层音量和单独发送开关统计。同一素材在同一列只混入一次。**隐藏视频或把不透明度设为零不会关闭音轨。** 若需要画面和声音一起消失，请另行关闭该层声音或取消对应列的发送。仅有画面的 MP4 不计入可用声源。
- 原有角色直播使用节目推子控制角色语音。场景中的虚拟主持使用独立的主持推子。只有启用了主持且开场画面中有相应角色时，才会显示这条声音路径。

- 净版录像会排除标记为「净版录像隐藏」的画面。若该层的声音仍送入录像，检查结果会列出对应的视频图层编号。隐藏角色时也要看「隐藏角色仍有声音」提示。即使只在横屏显示角色，竖屏推流也可能听到角色发言。两个画幅共用推流混音，取消主持的推流发送会同时影响两边。

检查依据为主场景启动设置。它不打开话筒验证信号，不开始推流，也不保证文件有非静音内容或角色一定会说话。备用期间可能强制静音。切场、更换设备或修改混音后，请观察节目电平并核对实际接收端。外部 RTMP 直转的声音由上游控制。

### 核对推流和录像的实际内容

以下测试使用随仓库提供的合成音视频和两个本机媒体进程。先在预检阶段检查没有建立发布连接，再对比两侧实际生成的 MP4。Windows 从项目根目录运行下列命令。Mac 原生工作流使用应用包内的媒体进程运行同一用例。

```powershell
$env:ORANGE_TEST_PROGRAM_WORKER = (Resolve-Path target/portable-0.2.190/orange-media-worker.exe).Path
node tools/test-support/native-check.mjs windows-routes cargo test --locked -p orange-media-worker --test interop -- --ignored --exact --nocapture --test-threads=1 preflight::audio_review_matches_decoded_stream_and_recording preflight::estimates_network_and_storage_before_publishing
```

请使用同一版本的便携目录，若目录不同，请相应调整路径。测试先检查净版排除画面后的声音提示，再核对正式试录的竖屏画面、推流声音和横屏静音录像。同时直接读取监听列 75 个连续音频块，共 144,000 个采样点，不打开播放设备。核对 `Audio routes` 记录中的各列、提示、预检连接数及两份解码音频的峰值。

### 独立工作台节目监听

可以[对比推流和录像](../packaging/windows/studio.md#对比推流和录像)，或直接选择一路混音跟随播放时钟监看。切换监听来源后需要手动开启，暂停或停录会断开录像监听。

录制或推流开始后，打开「录制与推流 → 节目监看」。默认只看画面。请先戴上耳机，核对「本机监听设置」中的音量和播放设备，再点击「开启节目监听」。初始音量为 40%。Windows 和 Mac 开发版均可点「刷新播放设备」另选输出。

首次打开播放设备可能需要几百毫秒。工作台先准备设备，再向媒体进程请求当前节目。场次、画幅、音频格式或回声检查未通过时不会写入节目声音。收到监听块和提交播放前都会检查时间，超过 240 ms 或时间戳在未来的块不播放。出现「监听数据已过期」时请检查设备与系统负载，再重新开启监听。

- 默认播放本场混音的「监听」列。选择「推流混音」或「录像混音」可直接试听对应输出，不改变监听列。修改调音台路由后，点「应用调音台参数」。节目画面在取得设备时钟后跟随播放位置，界面显示本机估计延迟。该数值不包含耳机的声学传输或第三方平台缓冲。
- 监听音量和「监听静音」只影响本机播放。默认按住提问时暂停本机监听，松开后恢复之前的音量和静音状态。独立工作台和 Windows 房间的直播问答默认另行锁定节目麦克风和系统声。监听恢复不会解除这两路静音锁。
- 为避免回声，Windows 不能在同一设备上同时采集系统声和播放节目。更换系统声来源前先「关闭节目监听」。多房间同时使用时，也要核对其他应用和房间的系统声来源。
- 关闭输出面板、切换监看画幅、进入备用、设备中断或切换默认播放设备后，请核对状态并手动重新开启。关闭监听不会中断录像和推流。外部 RTMP 直接转推不提供本机解码监听。

关闭输出面板时，独立工作台会丢弃本次监听的设备选择和音量设置。再次打开前请核对输出设备。仅收起「本机监听设置」会保留当前播放。要更改系统声音来源，需等到原来的监听订阅断开。Windows 原有房间仍使用自己保存的排练与直播监听偏好。

### Select a playback device on Mac

In the 0.2.190 development build, expand **本机监听设置**, click **刷新播放设备** and select your headphones under **监听设备**. When names repeat, use the number beside each name to distinguish them. Start **开启节目监听** after checking the selection. Switching the selection stops the current monitor. The studio forgets the choice when you close the output panel.

The studio sets [CurrentDevice](https://developer.apple.com/documentation/audiotoolbox/kaudiooutputunitproperty_currentdevice) on its playback unit. It checks the actual output before queuing audio and periodically checks the device identity. A missing selection, recycled device number or unexpected route stops playback. Refresh and reselect after reconnecting the headphones. With **系统默认输出**, a changed default also stops playback. An explicit selection can continue if the selected device remains active on the same unit.

To test on a Mac, connect a second output. Set `ORANGE_TEST_MAC_OUTPUT` to its exact menu label, leaving the system default unchanged. Run the following test with the same machine and device list.

```sh
cargo test --locked -p orange-streaming --bin orange-streaming -- --ignored --exact listening::device::tests::selected_output_advances_silently_without_changing_the_system_default
```

This checks a zero-filled stream, playback clock progress and the system default before and after the session. Separately check audible routing with headphones, unplug and reconnect during local recording, and verify the recording and system-audio feedback protection. Hardware routing and recovery still need native verification.

### 共享音频启动与自检

在「调音台」运行「音频共享自检」，或在 Windows 免安装版中使用下列命令。选一个新目录，每轮都检查合成音频、节目路由、预览重连和模拟快慢时钟。测试不读取设备。

```powershell
node tools/test-support/audio-check.mjs target/portable-0.2.182/orange-streaming.exe target/interop/audio-095 10
```

报告中的 `programme.verified_samples` 是已逐点核对的采样数。首块失败时可能为 0。某项计数缺失表示该项没有读数。自检如果收到媒体进程的错误回执，会区分采样不连续、缓冲丢弃、音频缺口、路由错误和实例变化。只有收到有效就绪回执且实例编号不同，才会提示预览和节目没有共用实例。报告不写入实例编号、设备名称或进程原始消息。

共享缓冲只保留 160 ms。第一次完整读取前，如果队列已有足够的连续采样、再来一包将超出容量且超出部分不多于 1,920 点，订阅端使用 60 ms 的等待期限。混音和采集继续工作，清空、断开和超时仍能打断等待。持续过载时仍会报告丢弃。这个机制不能弥补设备中断或长时间调度停顿。

### 节目监听复验

Windows 测试需要可用的 FFmpeg 和 Node.js，使用当前发布版媒体进程。先运行内存播放时钟测试，用固定测试图和脉冲检查音量、提问静音和监听路由。25 fps 只录制，30 fps 同时发送竖屏到本机回环接收器。此步骤不打开真实播放设备。

```powershell
cargo build --release --locked -p orange-media-worker -p orange-avatar-worker
$env:ORANGE_OUTPUT_TEST_HOME = (New-Item -ItemType Directory -Path "target/interop/listen-$([guid]::NewGuid())").FullName
$env:ORANGE_TEST_MEDIA_WORKER = (Resolve-Path target/release/orange-media-worker.exe).Path
$env:FFMPEG_BIN = (Resolve-Path target/interop/tools/ffmpeg/ffmpeg-9.0.2-essentials_build/bin).Path
cargo test --workspace --locked --bin orange-streaming production::tests::listening::session_bound_monitor_playback -- --ignored --exact --nocapture
if ($LASTEXITCODE) { throw "监听回环测试失败" }
node tools/test-support/studio-listening-report.mjs $env:ORANGE_OUTPUT_TEST_HOME
```

如需核对真实默认播放设备时钟，在同一终端另跑以下测试。测试只向设备写入全零采样，不修改系统音量，不采集麦克风或系统声。报告同时核对上一组回环结果。

```powershell
cargo test --workspace --locked --bin orange-streaming production::tests::listening::muted_default_endpoint_clock -- --ignored --exact --nocapture
if ($LASTEXITCODE) { throw "设备静音时钟测试失败" }
node tools/test-support/studio-listening-report.mjs $env:ORANGE_OUTPUT_TEST_HOME $env:ORANGE_OUTPUT_TEST_HOME
```

Mac 原生开发包可在构建时传入 `ORANGE_TEST_STUDIO_LISTENING=1` 和指向 FFmpeg 工具目录的 `FFMPEG_BIN`。需要真实时钟静音检查时再设 `ORANGE_TEST_SILENT_CLOCK=1`。执行 `sh packaging/macos/build.sh` 后核对输出目录的 `listening.json`。

报告中 `picture_clock_p95_samples` 是观测到的监看缩略图与设备播放位置之差的 P95，以 48 kHz 采样计数。除以 48 可换算成毫秒。`estimated_lag_p95_ms` 从监听出块时标和实际提交的采样位置估算。内存时钟固定模拟一块缓冲，真实设备全零写入只验证设备时钟和画面对时。两者均不能验证耳机发声、漏音、物理拔插或回声。[Windows 复验结果](evidence/windows-0.2.49-monitor.json)

## 检查共享通路

排查自检中断时，可对照报告中 `programme` 的 `first_queued_ms`、`min_queued_ms` 和 `max_queued_ms`，分别表示首块、最少和最多的读后缓冲。另记相邻混音读取的最大间隔 `max_read_gap_us`、定时唤醒最大迟到量 `max_late_us` 和采样送达最大间隔 `max_delivery_gap_us`，单位为微秒。发生缺口或丢弃时仍需判为失败。

在「独立场景制作」点击「音频共享自检」。测试工作台和媒体进程通过同一个独立采集进程接收递增的 48 kHz 合成采样值。不会访问音频设备、播放声音、连接推流平台或生成录音。完成后可点「保存音频报告」。也可使用 `orange-streaming.exe --check-audio 新文件.json`，Mac 本机可运行 `"Orange Streaming.app/Contents/MacOS/orange-streaming" --check-audio 新文件.json`。请检查退出码和报告，已有文件不会被覆盖。

要检查限时发言中断时能否自动锁定，请在顶部点击「麦克风静音保护自检」。这项测试会故意让合成音频队列溢出，分别检查 25 和 30 fps 下推流、录像与监听三路是否连续 9 块只保留背景声，以及旧确认能否被拒绝。通过后仍需用实际设备试录。详见[自检说明](timed-microphone.md#check-the-packaged-microphone-lock)。

| 自检动作 | 需要观察的结果 |
|---|---|
| 预览每块读 1,920 点，节目每块读 1,600 点 | 两端使用同一实例。节目端的推流与录制混音各 96,000 点逐点相同且连续，监听列全程为零。 |
| 预览停读至少 400 ms | 预览缓冲丢弃旧数据。清空后先得到静音，再次收到连续采样。 |
| 预览断开至少 700 ms | 节目仍在读取，预览可以接回原实例。 |
| 断开节目输入并结束媒体进程 | 节目下一块静音。预览清空后仍能读取同一实例的新音频，最后释放端点。 |

使用下面的命令可重复运行并记录两个程序的摘要。传入的目录必须尚未创建。脚本还会尝试使用已有报告名，确认程序拒绝覆盖。结果只覆盖合成信号和编码前混音。

```powershell
node tools/test-support/audio-check.mjs target/release/orange-streaming.exe target/audio-check-01 5
```

### 短时拥塞与丢弃

预览和节目分别使用自己的订阅读取线程。连续音频包超出本端 7,680 点缓冲上限 1 至 1,920 点时，订阅线程可以等待混音端腾出空间。如果缓冲还空着超过 1,920 点，先放入能容纳的部分，只暂存剩余采样。等待期间不再拉取新包，采集进程、混音线程和其他订阅继续工作。等待期限为 60 ms，同时受原有 160 ms 数据时限约束。若第一次读取释放的空间不足，继续沿用同一截止时间。采样的送达时间不随等待顺延。

限时解锁先清空旧语音。若采集一直连续，即使新声音尚不足以开始混音，也能先接收一部分，防止整包等待导致无法起播。再次清空时，已经入队但尚未读取的采样和仍在等待的余下采样一起作废。真正发生丢弃、信号中断或重连时，仍须重新确认解锁。详见[限时解锁后的缓冲处理](timed-microphone.md#how-the-reader-handles-a-burst-after-release)。

工作台和调音台在发生等待时显示累计次数。自检报告中的 `programme.space_waits` 表示等待缓冲空间的次数，`programme.space_timeouts` 表示其中超时的次数。同一包等待两次读取只计一次。

`programme.split_packets` 对应「分批接收」，是等待次数中先放入部分采样的包数。`programme.prefix_samples` 对应「先入队」，是等待前放入的采样总数。这两个数字不会计入丢弃量。

`programme.max_space_wait_us` 是最长实测等待时间，单位为微秒。系统调度可能使实际唤醒晚于期限。`programme.timeout_dropped` 是等待超时后写入该包时仍然溢出的采样点总数，已经包含在丢弃总数内。超时本身不表示丢音。持续积压时仍会丢弃超出上限的旧数据并报告数量。本端清空期间收到的旧包会被丢弃。场次历史和脱敏诊断的每分钟音频记录保留当时的累计读数。

## 音频输入时钟

音频设备和节目时钟的微小偏差可能在长播时耗尽或填满缓冲。预览与节目各自观察麦克风和系统声音的读取队列，不修改共享采集端的原始数据。每个输入用前四秒的平均余量确定参考值，此后每秒更新一次，滤除短时波动，允许约 1 ms 的误差。每秒最多调整 150 ppm，范围为 ±1,500 ppm。以 48 kHz 计，极限校正约为每秒 72 个采样。正值表示设备缓冲需要加快读取，负值表示需要放慢。节目每帧仍输出 1,920 或 1,600 个采样。

线性插值保留跨块的小数位置。单独重开推流、录制或监听的一路时，按实际消耗的设备采样和插值位置过滤旧声音。恢复采集、清空、溢出和断流时重新建立参考，不用旧采样延长停顿。输入时钟校正不能测量音画偏差。音画之间固定的早晚仍需在试录后手动设置。

本地场次的「音频时钟」事件按节目时间每分钟、主动断开和正常收尾记录。完整块比例包含等待和重新缓冲时间，只有完整块计入缓冲范围和校正峰值。累计调节点数为额外读取的采样数减去少读的采样数，缺块、丢弃及重连均为本次输入累计值。未选择的输入不产生事件。导出的事件不含设备名、设备标识或原始音频。

### 恢复时清理的采样

已开始播放的共享输入发生缓冲溢出后，首次恢复读取时只保留最新的完整块和正常余量。Windows 的余量为 40 ms，Mac 在两种帧率下均为 80 ms。「其中恢复时清理」是累计丢弃采样的一部分，无需重复相加。160 ms 的容量和过期时限保持不变。其他读取端独立运行。限时解锁会在中断时结束。

### 无设备复验

「音频共享自检」在原有进程共享验证后，分别以 25 和 30 fps 加速处理两分钟的合成音频。按 48,048 和 47,952 点每秒产生脉冲，模拟快、慢各 1,000 ppm 的设备。输入按 480 点分包并加入最多 4 ms 调度抖动。推流与录制各只保留一路，监听静音。报告中的 `programme` 记录实际核对的合成采样数、缺口次数、丢弃点数、读后缓冲最低值（毫秒）和混音循环最大调度迟到量（微秒），以及最长音频送达间隔（微秒，含正在等待的音频包）。这些数字仅反映本机合成信号的进程间传输。报告的 `simulated_clocks` 记录每路脉冲数量、绝对偏差 P95、峰值、末次偏差、累计调节点数和峰值校正量。偏差单位是采样点，除以 48 得到毫秒。时间基准来自模拟器，不包含真实采集延迟。

另有四小时队列模型，覆盖两种帧率、两种预留量、五种设备偏差。只推进缓冲与校正计算，未实际播出四小时。以下命令同时执行该模型、混音采样及发送隔离测试。

```powershell
cargo test --workspace --locked --lib -- audio::clock::tests audio::check::two_independent_device_clocks route_reopen --include-ignored --nocapture --test-threads=1
```

## 播出中切换输入

独立工作台在「调音台」中连接设备后，到录制与推流面板选择「切换播出音频设备 → 选用预览」。Windows 房间可直接在节目混音区的「切换播出音频设备」列表中选择。两处都需核对播出音量和发送去向，再点「确认接入本场」。音频设备与混音参数分开操作。切换沿用直播中的参数，不会自动采用预览音量。系统声音切换与节目监听互斥，请先停止节目监听，切换后再订阅以重新检查回声风险。

媒体进程只接受本地生成节目的已认证场次和当前混音版本。新输入在后台预缓冲。收到新鲜的完整音频块及预留量后，在一个节目块边界替换对应音轨并重置该输入的延迟。不会把两份输入叠加。新设备打开失败或 8 秒超时，原输入保持不变。更改混音、取消、全部断开均会使等待中的结果失效。断开单路无需等待新设备。场次记录只写入输入类型、操作结果和节目时间，不记录设备名称与标识。

音频共享自检还会用新的合成信号订阅验证切换、取消和过期版本拒绝。报告的 `switch_sample` 是节目采样位置。下面的 Windows 专项测试要求准备本地 FFmpeg。第一项让合成计数信号经过节目混音、AAC 编码、本地录像和两个回环接收器，强制将一次候选输入的截止时间提前。第二项启动发布版媒体进程，使用不存在的端点检查鉴权后的场次与版本约束、监听保护及失败时的录制连续性。两项均不需要物理音频设备。

```powershell
cargo build --release --locked -p orange-media-worker
$env:ORANGE_TEST_PROGRAM_WORKER = (Resolve-Path target/release/orange-media-worker.exe).Path
$env:ORANGE_TEST_NATIVE_EVIDENCE = (New-Item -ItemType Directory -Force target/interop).FullName
$env:FFMPEG_BIN = (Resolve-Path target/interop/tools/ffmpeg/ffmpeg-9.0.2-essentials_build/bin).Path
cargo test --workspace --locked --bin orange-media-worker switch_live_inputs_without_crossing_buses -- --ignored --test-threads=1
cargo test --workspace --locked --test interop live_audio_input_changes_preserve_recording_and_guard_monitor -- --ignored --nocapture
```

## 连接麦克风和系统声音

「信号中断」是已经开始收音后出现的断点次数，场次记录中的音频时钟摘要会按输入记录累计值。「重连」指设备连接恢复的次数。即使没有重连，超过 160 毫秒收不到新数据、采集端重置、队列溢出或正常读取时缺块，都可能中止[麦克风限时解锁](timed-microphone.md)。设备正常送来的静音采样不会触发保护。恢复后请核对设备和发送通路，再次确认。

预览和节目按房间、设备标识和输入类型复用采集。输出面板会标识「与预览共享」。每端独立读取、调音和清空缓冲。缓冲上限为 7,680 个采样点，约 160 ms。共享音频开始、恢复和现场切换输入时，先收齐一个节目块，再预留一段声音吸收跨进程调度抖动。Windows 预留 1,920 点（40 ms），25 和 30 fps 下分别需 3,840 和 3,520 点。Mac 预留 3,840 点（80 ms），25 和 30 fps 下分别需 5,760 和 5,440 点。与 0.2.192 相比，25 fps 的共享通路多预留 20 ms，首次出声或切换可能多等一个节目块。直接采集的预留不变。预留可能增加起播等待，正常播放不逐块增加延迟。发生中断时清空队列、重置延迟，等待原设备恢复，不改用系统默认设备。首开失败和已识别的授权撤销需要重新选择。

选择「选择麦克风」或「选择系统声音」后查看可用来源，点击具体设备的「连接」按钮才会打开采集。可以取消尚未完成的选择。Mac 读取来源列表时可能需要先处理系统权限对话框。权限拒绝后，请按界面提示到系统设置重新授权并再选设备。

- 麦克风接入后，调节输入音量、静音、延迟或降噪阈值。开启[讲话时自动压低背景音](speech-ducking.md)后，每路按自己的声音去向决定是否压低素材和系统声音。静音不会释放输入设备。
- 系统声音可能包含其他应用、通话和通知。只在有权采集时连接。请先佩戴耳机，再把必要的轨道送入监听并点击「试听混音」。试听音量独立，初始为 40%。
- Windows 使用 WASAPI 读取所选录音设备或指定播放设备的回环。若系统声音采集设备与默认试听输出相同，阻止播放。切换默认输出后需确认设备并重新打开试听。
- Mac 开发路径通过 [AVCaptureAudioDataOutput](https://developer.apple.com/documentation/avfoundation/avcaptureaudiodataoutput) 获取经用户授权的麦克风声音。系统声音使用 ScreenCaptureKit [音频订阅](https://developer.apple.com/documentation/screencapturekit/scstreamoutputtype/audio)，只添加音频输出，并配置[排除当前进程的声音](https://developer.apple.com/documentation/screencapturekit/scstreamconfiguration/excludescurrentprocessaudio)。关联的显示器用于建立采集，不能用来隔离单个窗口。采集进程还会从共享内容列表中排除工作台应用的声音。如果无法识别工作台应用，系统声音采集会停止并提示重选。实际声源范围、试听隔离与权限仍需在 Mac 上核对。
- 不要把输入静音、取消单路发送、关闭试听与释放设备混淆。「断开预览音频」不影响正在播出的输入。「断开播出音频输入」会移除本场的设备输入，可在同一场次重新接入。两个订阅都已断开才能释放设备。画面来源另由「解除全部预览绑定」管理。

## 合成信号验收

用自动化演练分别验证三路混音，不打开真实设备。440 Hz 模拟麦克风，660 Hz 模拟系统音频，880 Hz 模拟素材。

| 时间 | 推流 | 录制 | 监听 |
|---|---|---|---|
| 0–2 秒 | 系统声音 | 麦克风 | 素材 |
| 2–4 秒 | 麦克风 | 系统声音 | 素材 |
| 4–6 秒 | 静音 | 静音 | 静音 |
| 6–8 秒 | 麦克风延后 200 ms | 麦克风延后 200 ms | 素材 |
| 8–10 秒 | 麦克风 | 麦克风、系统声和一半素材音量 | 一半素材音量 |

在 Windows 源码根目录生成一组新证据。脚本按秒段分析实际输出文件，浏览器播放只用于复听。

```powershell
$env:ORANGE_TEST_SOUND_DESK = Join-Path (Resolve-Path target).Path ("mixing-" + [guid]::NewGuid().ToString("N"))
cargo test --offline --locked -p orange-streaming --bin orange-streaming audition:: -- --test-threads=1
node tools/test-support/mixer-report.mjs $env:ORANGE_TEST_SOUND_DESK
```

打开目录里的 `mixer.html`，可分别选择三路 WAV 和五个时间段。播放前先调低音量。振幅分析每段截取中间一秒，并另外逐块核对完整静音段和 200 毫秒延迟。Mac 的[构建脚本](../packaging/macos/build.sh)将保留本机测试生成的 `media/mixer` 子目录。运行同一个 Node 脚本可以交叉验证。

## 实机待验清单

- 在两端使用已获许可的真实设备验证首次授权、拒绝和重新授权、插拔、不同采样率、同型号设备和默认输出切换。
- 检查回声防护、耳机监听延迟、静音期间的隐私、断开后设备指示灯和工作台退出。Mac 需确认本进程试听不会进入系统声。
- 先验证 WAV 试录，再核对正式节目的实际推流、录像、监听三路结果。调音台修改不会自动改变正在直播的节目。请在输出面板中明确应用参数。真实直播的音画同步和长时间时钟漂移需单独验证。
