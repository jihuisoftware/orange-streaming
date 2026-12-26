# 本机双路持续发送与故障复验

这里使用临时房间、横竖屏色条、每秒一次的提示音和两个本机 FFmpeg 接收器。只监听和连接 127.0.0.1，不读取已保存的直播账号，不打开麦克风、摄像头或屏幕。完成测试后可在证据目录独立复核两路收流。

## 准备

在 Windows 开发机的仓库根目录执行。FFmpeg 和 FFprobe 需在 PATH 中，或通过 `FFMPEG_BIN` 指向二者所在目录。若验证发布候选版本，须使用待验安装包提取或安装得到的媒体进程，并记录其 SHA-256。

```powershell
cargo xtask verify-portable target/portable-0.2.100
if ($LASTEXITCODE) { throw "请先生成并校验本版免安装目录" }
$env:ORANGE_TEST_PROGRAM_WORKER = (Resolve-Path target/portable-0.2.100/orange-media-worker.exe).Path
$env:ORANGE_TEST_NATIVE_EVIDENCE = (New-Item -ItemType Directory -Force target/interop).FullName
Get-FileHash -Algorithm SHA256 $env:ORANGE_TEST_PROGRAM_WORKER
```

如尚无对应版本，先用 `cargo xtask package-portable` 构建一次。已有目录请直接校验。也可以将上面的路径指向需要验收的已安装进程。

## 下播与接收端告警

在本机房间或独立工作台下播时，媒体进程对仍在发布的各路发送 RTMP 结束指令。节目源正常结束时，发送任务先处理队列中的尾包。各路并行收尾，合计最多等待约 1 秒，每路结束指令和网络关闭最多等待约 300 ms。手动停用单路时不续发队列。上游报错、发布租约失效或写入被打断时，程序不会为了收尾而续发不完整的数据。

在场次事件中，「本机已写出结束指令」只说明本机写入和网络关闭调用完成。接收端的「上游已发送结束指令」说明它解析到了 RTMP 发布结束消息。仅检测到连接关闭、接收异常、本机停止接收会分别记录。只有在平台后台和播放器复核后才能确认平台状态。

使用上方的程序路径和 FFmpeg 配置进行复验。第一条命令建立本机节目源、转推和录制进程，检查单路停用、重新启用、正常结束、意外退出和有未完成握手时的下播。第二条命令分别用 FFmpeg 与本版媒体进程作为发送端，使用独立的本机 FFmpeg 收流并解码，生成 `comparison.json`。目录必须尚不存在。

```powershell
cargo test --locked -p orange-media-worker --test interop recording::shutdown::relay_propagates_shutdown_and_distinguishes_an_abrupt_upstream -- --ignored --exact --nocapture
node tools/test-support/rtmp-stop.mjs $env:ORANGE_TEST_PROGRAM_WORKER "target/interop/stop-$([guid]::NewGuid())"
```

持续发送试验把 FFmpeg 解复用 I/O 告警的首次观测时间和计数写入 `receiver-logs.json`。以请求下播为零点，负数表示下播前已经读到告警，此时测试失败。下播后的告警也会保留，并继续检验媒体包、解码、时间戳和结束指令。测量的是读取日志的时刻，不能据此推断 FFmpeg 内部错误起点或公网平台的行为。

## 媒体进程资源记录

从 0.2.80 起，独立工作台和本机房间在播出时显示媒体进程的驻留内存和本分钟平均 CPU。团队场次按当前播出节点的执行代次显示。看到「暂无新资源读数」时，先核对连接和节点时钟。工作台隐藏超过 15 秒或来自未来的读数。未取得数据时不能推断占用为零。

在本机场次详情或团队执行记录中展开「媒体进程资源」。曲线显示各分钟最后一次取得的内存值，表格给出采样峰值和最长采样间隔。中断超过 10 秒或缺少读数时需单独复核。对比预热后的末值、峰值与发送队列，避免只凭个别峰值判断资源增长。

- 每个媒体进程启动时记录基线，随后约每 5 秒采样，正常退出时再采一次。CPU 使用进程用户态与内核态时间之和的增量，除以对应的单调时钟间隔。一个逻辑核心持续占满显示 100%，多线程可能超过 100%。跨分钟区间归入区间结束前最后一毫秒所属的分钟。
- Windows 记录工作集，macOS 记录驻留集。Windows 另从本进程的 GPU 专用内存计数器取得可用读数，可能没有对应实例。峰值仅取成功采样中的最大值。没有合并桌面、共享采集、模型或独立角色进程的资源。该数据不参与账单。
- 本机历史保留每分钟一行，界面读取最近 1,440 行，完整诊断 JSONL 另含 `process_minute` 记录。读取异常行时标记 `unreadable`，不复制原始内容。团队服务按排期和代次分别保留节点上报的分钟记录，界面每场最多返回最近 1,440 行。发生崩溃时最后一次上报之后的消耗可能没有记录。

下方持续发送测试还会把场次记录与导出的资源汇总逐条比对，写入 `process-minutes.json`。外部测试进程通过系统句柄另存 `metrics.jsonl`，两者采样时点不同。若显存为空，报告需保留该限制。多进程总占用、实际跨机拓扑和完整 24 小时试验仍需单独测量。

### GPU 内存段与预算

Windows 工作台会在有新读数时显示媒体进程的 GPU 本地段和非本地段用量、系统预算。历史按分钟显示峰值、采样次数和其中超预算的次数。诊断的 `process_minute.stats.graphics` 保留同样的数字，不包含显卡名称或进程编号。

- 独立线程每隔约 4 秒通过 [DXGI](https://learn.microsoft.com/en-us/windows/win32/api/dxgi1_4/nf-dxgi1_4-idxgiadapter3-queryvideomemoryinfo) 读取各硬件适配器节点 0 的进程用量与预算。媒体采样只取尚未消费的最新读数，超过 8 秒丢弃。本地段查询失败或适配器变化时暂不显示，并重新枚举。无非本地段数据时仍能查看本地段。
- [本地段与非本地段](https://learn.microsoft.com/en-us/windows/win32/api/dxgi1_4/ne-dxgi1_4-dxgi_memory_segment_group)由显卡的访问方式区分。集成显卡的本地段可能使用系统内存。不要与专用显存、驻留集相加。系统返回用量为 0 且预算有效时保留 0，用量与预算同时为 0 的空读数不计。独立角色、模型服务、采集代理和桌面进程不在统计范围内。
- 多适配器显示同类段的合计。只要任何一个已测内存段的用量超过该段当时的[系统预算](https://learn.microsoft.com/en-us/windows/win32/api/dxgi1_4/ns-dxgi1_4-dxgi_query_video_memory_info)，本次采样就记录一次超预算。它不会自动修改分辨率或停止推流。请对照实际帧率和视频帧发送间隔排查。

本机可用以下测试复核硬件计数。需要支持 Direct3D 11 和 DXGI 1.4 的 Windows 显卡。测试创建两张 2048 × 2048 的离屏渲染目标，检查进程用量在分配时是否增长。不读取显示器、摄像头或其他窗口。

```powershell
cargo test --workspace --locked --bin orange-media-worker meter::gpu::segments::tests::dxgi_observes_this_process_allocating_and_releasing_render_targets -- --ignored --exact --nocapture
```

## 多路容量与发送速率复验

第一条命令离线检查 16 路推流和一路录像的估算，只有一个回环目标，其余使用 `.invalid` 地址。检查确认未建立回环连接、未创建录像或场次记录。这组配置不用于开播。

第二组使用独立工作台的开播流程，启动 16 个本机 FFmpeg 接收器。核对横竖屏各 8 路的速率合计，再停用目标 10，确认只统计其余 15 路。停用前后分别对照同一次状态采样中各路的读数。测试仅发送到本机，网络上行估算应为 0。测试结束后，FFprobe 逐路解码并核对画幅和音视频帧数，FFmpeg 解码单声道采样并检查非零峰值。输出写入新建目录下的 `fanout/result.json`。

```powershell
cargo test --locked -p orange-media-worker --test interop preflight::estimates_network_and_storage_before_publishing -- --ignored --exact --nocapture
$env:ORANGE_TEST_MEDIA_WORKER = $env:ORANGE_TEST_PROGRAM_WORKER
$env:ORANGE_OUTPUT_TEST_HOME = (New-Item -ItemType Directory -Path "target/interop/fanout-$([guid]::NewGuid())").FullName
cargo test --locked -p orange-streaming --bin orange-streaming production::tests::fanout::all_targets_report_fresh_rates_and_decode_in_their_requested_orientation -- --ignored --exact --nocapture
```

第二组要求 `FFMPEG_BIN` 指向 FFmpeg 与 FFprobe 所在目录。实际平均速率取决于画面复杂度，不能用色条的速率来确定公网开播所需带宽。试播前请查看[上行和录像空间估算](studio-output.md#估算上行和录像空间)。

## 单路立即重试与外部节目自动恢复

第一项在第二个接收端不可用时等待连续失败，重新开放接收后跳过当前等待。检查过期、重复、跨目标和跨场次的重试请求均被拒绝，健康路保持原连接。结束后原生解码两路接收文件和本地录像。第二项在工作台上实际点击「立即重试」，需要 FFmpeg。第三项使用外部 FFmpeg 节目，检查 60 秒中断后的自动恢复。重复运行时为工作台测试另建空目录。

```powershell
cargo test --locked -p orange-media-worker --test interop recording::retry::manual_retry_is_one_shot_and_keeps_the_healthy_connection -- --ignored --exact --nocapture
$env:ORANGE_TEST_MEDIA_WORKER = $env:ORANGE_TEST_PROGRAM_WORKER
$env:ORANGE_OUTPUT_TEST_HOME = (New-Item -ItemType Directory -Path "target/interop/retry-$([guid]::NewGuid())").FullName
cargo test --locked -p orange-streaming --bin orange-streaming production::tests::publish::button_skips_one_backoff_without_changing_recording -- --ignored --exact --nocapture
cargo test --locked -p orange-media-worker --test interop healthy_destination_is_continuous_and_failed_destination_resumes -- --ignored --exact --nocapture
```

第三项让一路固定的回环地址中断转发，关闭旧接收器，中断期间拒绝新会话。60 秒后启动新接收器并恢复转发。每次接收用独立端口，避免 Windows 拒绝复用旧监听端口。回环转发器不解码或修改媒体。以启动新接收器前为起点，`send_ms` 记录首次收到发送进度，`decoded_ms` 记录 FFmpeg 从仍在增长的接收文件中首次解出测试画面，须小于 30 秒。正常播出的一路还要检查时间戳连续，恢复路的关键帧和媒体包内容须与正常路相符。本机恢复时间不能替代平台播放器测量。

### 外部输入暂停后集中恢复

使用同一个外部节目连接暂停向转推端送入数据，期间套接字保持打开。确认发送进度超过 3 秒未更新后，原连接不能登记新的观看结果。随后恢复转发全部积压数据，检查媒体仍从原连接发出、发送队列无溢出且接收端录像继续增长。打印的 `queue_peak` 是发送队列的消息数峰值，不是时间。

```powershell
cargo test --locked -p orange-media-worker --test interop recording::silent_link::stale_media_cannot_confirm_a_viewer_until_the_same_connection_resumes -- --ignored --exact --nocapture
```

有转推目标时，若 24 个接流事件在 10 ms 内集中到达，接流任务等候一个 1 ms 计时器，让发送任务有机会消化积压。实际等待时间受系统调度影响。没有增加队列容量，也不等待特定目标的网络回复。持续过载或网络中断时仍可能需要重新连接并等待关键帧。

## 单个画幅编码中断

先按[硬件编码复验](studio-output.md#windows-硬件编码)设置 `FFMPEG_BIN` 与 `ORANGE_TEST_HARDWARE_ENCODER`。本项使用 Windows 测试程序中的硬件编码线程和实际接收端。测试程序在调用编码器之前模拟一次暂停、一次返回错误和另一次暂停。发布程序没有注入入口。单独运行本项以独占本次测试进程的监看和场次记录。

```powershell
$env:ORANGE_TEST_NATIVE_EVIDENCE = (New-Item -ItemType Directory -Force target/interop).FullName
cargo test --workspace --locked --bin orange-media-worker hardware_stall_and_reopen -- --ignored --test-threads=1
```

使用 540p25，竖屏第一次暂停 480 ms，期间切换紧急备用。检查备用在所有画幅完成编码前保持待确认，接收器恢复后的前十帧没有旧色条。退出备用后让竖屏报错，核对程序能在原设备上重新建立编码。再改录横屏，第二次让竖屏停顿。验证横屏录制没有被切成多段，横屏收流音视频时间戳连续，竖屏的三处间隔后都从关键帧起播。逐个解码收流文件与录像，检查诊断没有本机设备标识与原始错误。

`encoder-*/result.json` 中 `boundaries` 是接收文件中恢复帧的零起始序号，`parts` 是各分段解码帧数。`diagnostics.jsonl` 记录从节目线程发现中断到重新提交关键帧的时间，不含发现前的等待、网络和播放缓存。超过等待时间的帧直接舍弃。同一线程尚未返回时不会再开一个编码实例。驱动永久挂起、物理拔除、显卡重置及多个画幅同时失效仍需实测。

## 连接未断开但不再传输

使用一个临时的 720p25 测试节目，同时向本机 FFmpeg 接收端和另一个本机媒体进程推送同一横屏画面并独立录像。第二路通过仅监听回环地址的测试转发器。先收到匹配的 RTMP 探测响应，再让转发器双向丢弃数据，保持 TCP 连接打开。观察发送端因反馈超时而单独重连这一路。测试程序在观察到重试后立即恢复转发。

```powershell
cargo test --workspace --locked --test interop recording::silent_link -- --ignored --nocapture --test-threads=1
```

每次运行模拟两轮故障。测试核对健康目标连接号、录像分段数、两类输出的逐帧时间、故障端三份收流文件的首个关键帧和解码音频。另核对历史中的故障类型、连接和关键帧等待时间，以及 JSONL 中的脱敏结果。场次详情按最新故障优先显示，测试按发生时间配对。

- `detected_ms` 计量从开始丢弃数据至本机控制端观察到反馈超时的间隔。
- `send_ms` 与 `decoded_ms` 都从测试程序恢复转发时开始。前者止于本机上报新连接正在发送，后者止于 FFmpeg 从新接收文件解出非纯色画面，包含轮询和解码器启动时间。
- `connect_ms` 与 `keyframe_wait_ms` 分别计量本次发布连接协商时间，以及协商完成后取得首个可用关键帧的等待时间。常规关键帧间隔及上游信号也会影响结果。
- 结果位于本轮 `recording-silent-link-*/result.json`。未明确支持探测回复的接收端不会仅因缺少回复而触发超时。对这类接收端仍应核对观看端音画。

## 单路中断与恢复

```powershell
cargo test --workspace --locked --test interop -- endurance::timeline_observes --ignored --nocapture --test-threads=1
```

测试在 57 秒左右终止自身创建的竖屏接收器，63 秒左右恢复监听。横屏接收器持续收流。第 123 秒后主动加入 160 ms 音频延迟，录像超过 145 秒后收尾。检查故障行是否跨分钟合并、横屏包时间戳是否连续、恢复后的竖屏首帧能否解码，以及本地 MP4 完整检测是否识别到片尾偏差。这里的 P95 故意超过正式质量门槛，测试用于验证告警能力。

`sync-timeline-*` 目录中的 `healthy.flv` 是健康路，`before.flv` 为突然停止前的收流，可能没有正常尾部。`after.flv` 为重启后的收流。`programme.mp4`、`sync.json` 是本地录像和逐次检测值。接收器重启至观测到数据的时间由轮询估计，离线再完整解码确认恢复文件。不能据此推断真实平台首个可观看画面的时刻。

## 持续发送

默认使用系统视频编码器。需要验收 Windows 硬件编码时，先按[硬件编码复验](studio-output.md#windows-硬件编码)设置本机的 `ORANGE_TEST_HARDWARE_ENCODER`。选定设备必须仍在硬件列表里。测试记录包含编码器名称，并在两路建立后核对实际节目的视频设置。

先用短时长试运行。再将 `ORANGE_LOCAL_SOAK_SECONDS` 设为 14400 运行 4 小时。允许 15–14400 秒。时长从两路都已发送后计算，额外等待至少一秒节目时钟余量，结束后还需解码检查。测试前要求证据盘空闲超过 3 GiB，运行中低于 1 GiB 时停止。此阈值不预留空间，请按实际速率预估磁盘开销。长测期间保持机器供电，避免睡眠。

```powershell
$env:ORANGE_LOCAL_SOAK_SECONDS = '15'
cargo test --workspace --locked --test interop -- endurance::controlled_dual_output_soak --ignored --nocapture --test-threads=1
```

`sync-soak-*` 是当前测试独立目录。测试中的 `metrics.jsonl` 记录进程 CPU 累计时间、工作集、节目帧号和两路质量。长测约 5 秒一次。可在该次目录下新建空文件 `stop.request` 请求提前停止。提前停止、测试进程异常退出、仅有采样或尚未完成解码的运行都不计作通过。

完成后要求两路从关键帧开始，视频和音频时间戳各自连续，无重试、漏帧、积压丢包或场次观测丢失。使用 FFprobe 流式检查包时钟，用 FFmpeg 流式解码画面和 PCM，按 48 kHz 时间轴核对提示音和闪帧。两路偏差绝对值 P95 应不超过 100 ms，另检查首尾差和前后段中位数变化是否小于 10 ms。查看 `out0.sync.json`、`out1.sync.json` 核对每分钟分布和异常点。结果写入 `result.json`。资源持续增长仍需单独评估。

### 核对两路同时发送时长

从 0.2.82 起，`soak-audit.mjs` 会逐路对照诊断中的连接编号、首次上报和最后进展，独立计算交集，核对 `send_review` 与 `result.json`。本机无中断用例要求每路只有一次发送连接，交集只有一段。首尾采样允许合计少于目标时长最多 2 秒。报告保留实测毫秒数。此容差只用于回环测试，实际平台连续 4 小时的要求不变。

0.2.99 起另核对四条有效载荷轨道。诊断中每条轨道应只有一段，包数和接收文件解复用的实际包数相同。独立脚本用四轨中最晚的首包和最早的末包计算连续交集，核对 `result.json` 和 `send_review` 的 `av_overlap`。这项基于发包时间，不使用上报采样的 2 秒容差。

### 模拟只有声音或只有画面

使用上面配置的媒体进程、FFmpeg 和本机回环。第一项运行 MP4 和 FLV 两种录制，先让转推只发音频，再让它只发视频并重复送入音频配置。检查两路接收器分别从第 25、175 帧开始，解码核对音视频包数和内容，确认字节进度未断而音画交集分为两段。第二项保持同一连接约 3 秒不送数据。第三项让一路在对端无响应后重连两次，检查健康目标不重连。

```powershell
cargo test --locked -p orange-media-worker --test interop -- --ignored --exact --nocapture --test-threads=1 recording::avc_ingest::corrected_idr_and_track_stalls_recover_without_reconnection recording::silent_link::stale_media_cannot_confirm_a_viewer_until_the_same_connection_resumes recording::silent_link::silent_transport_recovers_on_fresh_video_and_keeps_other_sends_continuous
```

## 生成离线报告

安装有 Node.js 时，在 PowerShell 设置 `$run` 为本次测试输出的独立目录，再运行以下命令。此脚本只用于开发复验，桌面程序无需安装 Node.js。

```powershell
node tools/test-support/quality-report.mjs $run
```

脚本读取已写完的指标行和结果，生成该目录下的 `report.html`，包含帧率、工作集、队列和同步摘要。不嵌入录制文件或账号。没有结果时只标记为阶段快照，不能据此判断进程是否仍在运行。中途生成的页面不会自动刷新。

## 录像故障隔离

在 Windows 机器上运行以下测试。FFmpeg、FFprobe 仅用于本地收流和回放。无需填满磁盘，也无需打开摄像头或推送到真实平台。

```powershell
$env:ORANGE_TEST_NATIVE_EVIDENCE = (New-Item -ItemType Directory -Force target/interop).FullName
cargo test --release --locked -p orange-media-worker --bin orange-media-worker -- live_faults_are_isolated --ignored --nocapture --test-threads=1
```

仅测试二进制包含写入停顿、模拟容量读数和部分写入后返回磁盘已满的逻辑。它使用真实节目时钟、H.264/AAC 编码、两个本机 RTMP 接收端、独立写入线程、磁盘文件和场次数据库。测试共启动六次录制，分别覆盖积压超限、改目录继续、触发容量预留、MP4 半写入失败、FLV 半写入失败与最后恢复、反复暂停。复验全部完成分段及两个恢复副本，核对原件未变化、两路网络输出无重连、时间戳连续。

`storage-*` 目录中的 `result.json` 汇总两路视频帧数、各次录制状态、队列峰值与写入耗时。`diagnostics.jsonl` 用来核对脱敏导出。真实磁盘写满、存储卡突然拔出、系统失去响应和断电恢复需要在指定隔离环境中另行验证。

另用发布版媒体进程执行 Windows 文件锁测试。它只在本次新建的临时目录中，对媒体进程自己创建的录制文件施加短时写入限制。MP4、FLV 均需报告写入失败，解锁后为原件另存恢复副本，并在原连接上重新录制。此项验证 Windows 返回的真实写入错误，不涉及填满磁盘。

```powershell
cargo test --workspace --locked --test interop -- recording::locked_recording_files --ignored --nocapture --test-threads=1
```

如需查看故障注入测试的汇总报告，在本地将 `$storageRun` 设置为该次 `storage-*` 目录，运行 `node tools/test-support/storage-report.mjs $storageRun`。脚本核对六次录制、诊断文件和分段数量，并生成静态 HTML。

### 实际剩余空间与双路收流

以下用例使用发布版媒体进程。先确认临时卷有 1 GiB 至 1 TiB 可用空间。在 Windows 临时目录中最多写入 32 MiB 测试数据，通过提高本次录像的预留值触发保护。不要填满系统盘。

```powershell
cargo build --release --locked -p orange-media-worker
$env:ORANGE_TEST_PROGRAM_WORKER = (Resolve-Path target/release/orange-media-worker.exe).Path
cargo test --locked -p orange-media-worker --test interop recording::storage_volume::native_reserve_stops_only_the_recording -- --ignored --exact --nocapture
```

Mac 在[原生构建](../.github/workflows/native.yml)中使用打包的媒体进程。仅在新建并核对设备号和容量的 96 MiB HFS+ 临时磁盘映像中执行写满测试。检查填充文件是否收到系统的 `ENOSPC`，另行记录录像写入线程实际报告的原因。预留保护可能先于写入错误生效。

复核日志中的 `Storage isolation`。录像停下后换目录和画幅重新开始。期间横竖两路回环 RTMP 连接标识应不变，重试与跳帧数应为零。检查已完成分段，解码两路接收文件和恢复后的录像，核对同步脉冲无缺失、绝对音画偏差 P95 不超过 100 毫秒。此测试不覆盖物理盘突然拔出或断电。

### MP4 分段收尾失败

Windows 可沿用上面的发布版媒体进程和 `ORANGE_TEST_PROGRAM_WORKER` 设置。在本次测试自己创建的目录里，程序只锁住第二段 MP4 的四个时长字节。媒体追加写入照常进行，在切换到第三段时，第二段无法回填时长。

```powershell
cargo test --locked -p orange-media-worker --test interop recording::storage_volume::failed_duration_patch_preserves_the_next_segment -- --ignored --exact --nocapture
```

预期场次记录标出第二段收尾失败，第一段和第三段都保留，重新开录后还有一段竖屏录像。用原生回放逐段核对画面与音轨，第二段另存恢复副本，逐字节检查原件不变。再核对两路 RTMP 连接和同步脉冲。此项使用真实文件锁，不涉及物理盘损坏。

常规测试中的 `recording::writer::rollover` 另测切段时关键帧损坏、上一段迟到的音频包损坏、文件头或索引部分写入、创建新分段失败时的自动删除保护。模拟包只用于核对封装和索引，实际解码由上述发布版测试覆盖。

## 团队多节点复盘

在各自团队的执行记录中导出[整场质量 CSV](../packaging/windows/team-service.md#逐目标发送质量与整场导出)，逐场运行 `verify-quality`。对照实际收流，检查每次接管的节点编号、起止时间、未收尾和缺失的分钟、队列峰值、帧间隔与资源变化。按分钟归档仅覆盖媒体进程及其目标，不能代替接收器的并发连接记录，也不能证明节点物理隔离或持续观看。

### 单个目标跨分钟中断

Windows 团队回环测试可另设 `ORANGE_TEST_TEAM_CROSS_MINUTE=1`。沿用团队权限与接管测试所需的临时 PostgreSQL、节点程序、中文合成和 FFmpeg，设置新建的 `ORANGE_TEST_SCHEDULE_EVIDENCE` 目录，运行下列命令。仅在独立测试环境执行。

```powershell
$env:ORANGE_TEST_TEAM_CROSS_MINUTE = "1"
cargo test --workspace --locked --test tenancy postgres_membership_revocation_and_draft_isolation -- --ignored --exact --test-threads=1 --nocapture
```

用量核对阶段在本代第 54 秒左右关闭第一个接收器，等待下一分钟超过 2.2 秒，再恢复监听。核对中控中的等待时间、更换连接后的帧间隔、执行记录和 CSV 复算。测试用 FFmpeg 从新接收的文件解码一帧，同时对照健康目标帧数与计量读数。实验数据保存到该次排期目录下的 `video-gap.csv` 和 `video-gap.json`。另一个开关 `ORANGE_TEST_TEAM_ROLLOVER=1` 控制双团队接管测试中健康房间的持续时间，两者可以同时启用。

测试结束后用 `node tools/test-support/team-video-gap.mjs <该次 schedule-* 目录>` 复核。脚本用 CSV 中每个目标的首尾时刻复算交界间隔，核对健康路累计帧数、重连路恢复后的帧数、两份接收文件的首个关键帧和音视频包时间戳，再通过 FFmpeg 完整解码。此脚本只适用于上述双目标受控故障测试。一般场次使用 `orange-team-server verify-quality 文件名.csv`。

## 双团队循环播出复验

Windows 本机使用独立的临时 PostgreSQL 库、两个团队、两个不同的逻辑节点和四个回环接收端。测试各自创建两个场景，按排期同时启动两个房间。每间房都有横屏和竖屏两路输出。只使用内置角色、测试色块、已安装的本机模型和简体中文合成。无需真实账号、摄像头或麦克风。

准备好包含 `initdb`、`pg_ctl`、`createdb`、`psql` 的 PostgreSQL 工具目录、FFmpeg、Node.js 与已运行的本机 Ollama。先确认已安装要测试的本地模型，并完成预热。示例使用免安装版的三份配套程序。在仓库根目录用 PowerShell 运行，工具路径可按本机调整。

```powershell
$env:ORANGE_TEST_TEAM_SERVER = (Resolve-Path target/portable-0.2.100/orange-team-server.exe).Path
$env:ORANGE_TEST_PG_BIN = (Resolve-Path target/postgres-tests/pgsql/bin).Path
$env:FFMPEG_BIN = (Resolve-Path target/interop/tools/ffmpeg/ffmpeg-9.0.2-essentials_build/bin).Path
$env:ORANGE_TEST_TEAM_MODEL = "gemma4:26b"
$env:ORANGE_OLLAMA_THREADS = "12"
$env:ORANGE_TEST_TEAM_SOAK_SECONDS = "180"
$env:ORANGE_TEST_TEAM_CYCLE_SECONDS = "60"
$env:ORANGE_TEST_SCHEDULE_EVIDENCE = (New-Item -ItemType Directory -Path "target/interop/endurance-$([guid]::NewGuid())").FullName
cargo test --workspace --locked --test tenancy sustained_two_team_playout -- --ignored --exact --nocapture
if ($LASTEXITCODE) { throw "双团队复验未完成" }
node tools/test-support/team-endurance-report.mjs (Join-Path $env:ORANGE_TEST_SCHEDULE_EVIDENCE 'endurance')
```

- 时长 60 至 86,400 秒，按四路都开始解码后计时，执行中的一轮会继续完成。循环间隔 30 至 1,800 秒。可用 86,400 秒和 900 秒间隔进行本机整日复验。至少留出两轮时间才能覆盖两种负载。测试中请避免同时进行大型编译，先检查数据库所在磁盘的剩余空间。
- 奇数轮两房依次切换至静音备用、交还主场景、插播并打断、生成中文草稿、检查审核前静音和批准后播报。此时还检查另一间房没有收到声音。偶数轮同时执行。每条指令会以同一请求编号重复提交，核对回执相同，并核对跨团队访问被拒绝。
- 四路 FFmpeg 解码器检查画幅、各自的标识色块、25 fps 视频时间戳、48 kHz 音频采样及语音活动。语音检测使用满量程 2% 的门槛。只保留计数和测量，不保存原始收流。只允许在请求下播后读到解复用 I/O 收尾提示。每路独立统计连接次数与并发峰值。
- 结果在新目录的 `endurance` 子目录。约每五秒追加解码计数，每轮保存命令与审核时间，收尾时导出两个质量 CSV 和 `result.json`。报告复算四路帧数与费用，核对质量 CSV。打断至观察到连续 400 ms 静音的耗时包含控制请求、收流、解码和等待时间，与本机角色停声指标分开。
- 如需提前结束，在上述子目录中新建空文件 `stop.request`。测试会尝试正常下播并报告未完成。临时数据库和配置信息随测试清理。中途退出、只有部分日志、缺失的 GPU 数据和未测的物理节点必须如实保留待验状态。

## 尚需独立验收

此测试不测 GPU 显存、真实设备、平台、模型或角色负载。真实双平台 4 小时仍需两个不同的授权账号、观看端复核与故障演练。24 小时验收仍需两个团队、两间房、两个独立工作节点、四路接收，定期切场、对话、插播、打断，并记录显存、进程资源及隔离恢复情况。详见[发布标准](roadmap.md)。
