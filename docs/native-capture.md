# 本机画面采集与窗口自检

## 先检查窗口采集

从「独立场景制作」点击「窗口采集自检」。自检会新开一个色条窗口，预览和独立的后台节目进程分别订阅同一采集来源。程序检查色条和移动标记，主动断开预览至少 700 毫秒，确认后台节目至少两次看到标记位置变化。随后重新接入原采集实例，放大窗口并再次检查移动，最后等待订阅和采集进程释放。保持窗口可见即可。按 Esc 可取消。自检进程只会接受属于自身进程且标题匹配的测试窗口，不会改采整个显示器或用户的应用。它不载入直播间、不请求摄像头和麦克风、不推流。

回到编辑器查看结果，点击「保存自检报告」可写入一个新 JSON 文件。报告包含版本、系统和架构、两次尺寸、标记移动像素、位置样本数、共享状态、断开时长、后台图像变化次数、重接结果、耗时、资源释放状态与错误，不包含截图、窗口标题或设备标识。色条画面在内存中处理。

脚本调用可以在 Windows 运行 `orange-streaming.exe --check-window 新文件.json`，在 Mac 本机运行 `"Orange Streaming.app/Contents/MacOS/orange-streaming" --check-window 新文件.json`。文件名必须尚未使用。等待进程结束并检查退出码。失败时如已产生报告，查看 `error`。图形系统在程序启动前就报错时可能没有报告。macOS 可能提示授予录屏权限，使用应用内按钮更方便定位实际请求权限的程序。

自检仅验证单个受控窗口的观察、运动、缩放和释放，不能证明多屏切换、特定游戏、摄像头或真实平台直播可用。运动判断要求每个尺寸至少观察到三个不同位置，移动总量达到画面宽度约五分之一。跨过一秒循环边界的标记只累计实际移动量。宽高都必须增大超过八分之一。

## 选择、取消与停止

使用[局部遮挡](source-masks.md)可隐藏来源中的固定区域。它不会改变采集权限或自动跟踪窗口内容。重新绑定或调整窗口后请复核两种画幅。

1. 在独立编辑器中添加「窗口」「显示器」或「摄像头」图层。只添加图层不会启动采集。点击「选择…」后读取本地来源列表，Mac 可能在此时弹出系统授权请求。
2. 在列表中点击具体来源开始预览。显示器采集会纳入该屏幕上的通知和其他窗口。窗口采集只读取指定窗口。摄像头采集只接入视频。没有可用来源时，请检查系统权限与连接，再手动打开列表。
3. 可在扫描期间点击「取消选择」或按 Esc。切换场景、更换选中图层、锁定及删除选中的图层，也会丢弃尚未完成的选择。系统权限对话框可能需要单独关闭。取消不会解除原本正在预览的绑定。
4. 点击「解除绑定」停止使用当前图层的来源。点击「解除全部预览绑定」可移除此编辑器内所有场景、隐藏层与锁定层的采集绑定。撤销和重做不恢复已经解除的设备。预览和实际播出的来源分别控制。若正在直播，请在中控确认切场或下播，其他订阅者也释放后设备才能停止。
5. 关闭窗口或移交模板后需要重新绑定。场景与素材包只保留来源类型、布局、延迟及中断保护设置。设备和系统标识不会进入这些文件。

## Reuse a local input across scenes

[Review capture bindings](capture-bindings.md) in the studio or a local Windows room. Start with one verified preview, select the missing layers individually and confirm before applying. Camera limits follow the reviewed source. Crop, placement and per-layer picture delay remain local to each destination.

## Lock the reviewed capture size

Select a bound window, display or camera in the independent studio or Windows room editor. Check the preview, [source masks](source-masks.md), crop and both canvases. For example, choose **锁定采集尺寸 1280 × 720**. This enables loss protection and keeps it on until the lock is removed. The button requires a frame from the current binding. An edit to a draft only affects the programme after a take.

The lock checks the image delivered by the capture pipeline before delay, crop, scaling, masks or animation. It does not check a device's advertised mode or a window's outer coordinates. Changing the output canvas does not change the lock. A window can reflow, a page can scroll, or a source can be rescaled to the same delivered dimensions. Review the content separately. Use emergency standby immediately if sensitive content might be visible.

- A mismatch blocks an ordinary local start or take. Preloading assets alone does not open the device. The worker checks again during activation and at the frame boundary. A supervised show configured to start covered keeps its existing standby policy.
- A mismatch suppresses every view of the same bound source in that scene before the video delay queue. Two camera layers with different limits can have separate locks. Each lock compares its own delivered image. If the protected source contributes to any selected output, an in-show mismatch triggers silent standby on all canvases, the recording and the monitor. Both sides of a transition are checked.
- Restore the original size, or choose **解除尺寸锁定** in the draft, inspect the new picture, check every mask, lock the revised size and take the updated scene. Unlocking leaves ordinary loss protection on. A recovered source still requires manual programme return. A layer hidden on both canvases does not hold a lock on another visible layer.
- The optional `capture_size` pair travels in scene and layout files without a device identifier. Rebind explicitly on the receiving host. Use matching desktop and worker builds. Older readers can reject scenes with this field. Scenes without a lock retain their existing behaviour.

### Verify with generated input

```powershell
cargo test --workspace --locked -- capture_size exported_capture_is_layout_only transfer_has_no_source_names
$env:FFMPEG_BIN = (Resolve-Path target/interop/tools/ffmpeg/ffmpeg-9.0.2-essentials_build/bin).Path
$env:ORANGE_TEST_PROGRAM_WORKER = (Resolve-Path target/portable-0.2.188/orange-media-worker.exe).Path
$env:ORANGE_TEST_NATIVE_EVIDENCE = (New-Item -ItemType Directory -Path (Join-Path $env:TEMP ([guid]::NewGuid()))).FullName
cargo test --workspace --locked --test interop -- capture_size_lock_rejects_wrong_take_and_covers_before_delayed_frames --ignored --nocapture --test-threads=1
if ($LASTEXITCODE) { throw 'Capture size test failed' }
node tools/test-support/video-input-report.mjs $env:ORANGE_TEST_NATIVE_EVIDENCE --size-only
```

The Windows test uses a dedicated colour window. The test reads the delivered dimensions from the shared preview because desktop scaling can change the requested size. It checks a refused take, resizes the masked window with a 200 ms delay configured, checks both local receivers and the MP4, and confirms recovery waits for the operator. It never selects a user's application window, desktop or camera.

## Windows 窗口还原

采集中的窗口被隐藏或最小化后，程序清除该来源的最新画面，释放旧采集会话和帧池。窗口重新可见时，程序核对原窗口身份和当前尺寸，再为同一个来源建立新会话。若原窗口已关闭，请重新选择。即使新开的窗口同名，程序也不会按标题自动接入。受保护的图层触发整场备用后，请先检查恢复的画面，再手动确认返回节目。

Windows 上调整窗口大小时，程序会先比较原窗口的宽高，检测到变更后立即移除旧画面。窗口位置变化不会触发这个保护。新帧的像素尺寸仍以采集接口为准。若窗口边框或显示缩放发生变化，系统报告的窗口大小与画面像素大小可能不同。启用来源保护后，请检查恢复的画面再返回节目。

可在自建测试窗口中依次执行隐藏、改色、改尺寸和还原。核对恢复后的颜色、比例及录像内容，单看状态变为可用无法判断画面是否已经更新。应用内「窗口采集自检」检查共享、缩放和重接，隐藏及还原由 Windows 专项测试单独覆盖。

## Mac 开发路径

独立制作窗口的开发包暂以 macOS 14.0 为最低构建目标。窗口与显示器使用 [ScreenCaptureKit](https://developer.apple.com/documentation/screencapturekit/capturing-screen-content-in-macos)，按 [pointPixelScale](https://developer.apple.com/documentation/screencapturekit/sccontentfilter/pointpixelscale) 和内容尺寸设定采集大小。摄像头使用 [AVFoundation 视频权限](https://developer.apple.com/documentation/avfoundation/requesting-authorization-to-capture-and-save-media) 和设备发现接口。正式最低版本与两种处理器的交付范围待实机验证。

- 窗口按进程、应用标识和窗口编号匹配，使用单窗口过滤器。显示器使用系统显示编号以及厂商、型号、序列和单元编号联合核对。系统撤权、来源关闭或身份不符时不会选择替代来源。已出过画面的窗口隐藏后，若系统仍能识别原窗口，程序会清空画面并等待窗口还原。若已提示重选，请还原后重新选择。
- 屏幕采集仅订阅画面输出，关闭鼠标和系统音频。按照来源比例缩小到最长边不超过 1920 像素，目标上限 30 fps。窗口缩放时重算采集尺寸。系统明确报告画面未变化时可保留最后一帧，但隐藏、暂停或失效事件会清除画面。
- 摄像头单独请求视频权限，按设备唯一标识和型号重新核对。可选宽度上限 640、1280、1920，目标取帧上限 15、25、30 fps。尝试使用不超过上限的可用预设。原设备出过画面后短暂断开时，只尝试恢复同一设备。撤销权限后需要重新选择。可用分辨率及帧率取决于设备。
- 系统回调只发布最新画面。对像素格式、尺寸和行跨度进行检查，在释放系统缓冲区前完成复制。停止后不再接受旧回调。Mac 开发版系统声音和麦克风使用独立的[音频输入](sound-desk.md)，必须单独选择。Mac 已接入录像和推流路径，尚未在真机验证。独立编辑窗口与媒体进程已接入本机共享视频采集，尚未在 Mac 实机验证。

### Restore the selected Mac window

After a window has delivered a picture, minimizing or hiding it can leave the original window in the system catalogue. In that case the worker clears the picture, retires the stream and waits. It can resume only if the same window number, process and bundle remain available at each check. The new stream must supply its own first picture. An idle callback or a queued picture from the retired stream cannot restore it.

If the window disappears from the catalogue, the stream stops unexpectedly, permission is lost or the window was hidden before the first picture, select the source again. The worker never switches to a display or searches for a matching title. If standby took over, verify the new picture before returning manually. On a resize, frames from the previous dimensions are discarded.

To check on a Mac, use a dedicated window. Hide it, change its contents and dimensions, then restore it. Confirm a placeholder while hidden and the updated pixels after restore. Repeat with a size lock, then close the window and create another with the same title. Check that the replacement stays off air. Repeat with screen access revoked. Record whether the original window remained listed during each hide.

### Short interruptions and delayed layers

The shared producer can replace a surface between two reads. The next pull signals the break before sending the new image. If a preview or programme misses that signal between ticks, its next sample reports a gap once. This clears delayed pictures and invalidates holds separately for each reader. A new reader starts directly with the latest image. Raw size inspections see the current surface without consuming the pending interruption for a scene. The shared producer ID stays stable. An actual loss on a protected layer can require manual return even when the window comes back quickly.

Run `cargo test --locked -p orange-capture --lib reconnected_surface_between_pulls` for the shared transport and delayed layer test and `cargo test --locked -p orange-capture --lib window_retirement_fences` for callback ordering. Both use generated frames.

## 预览和播出如何复用设备

During a local show, [cover all camera layers or all windows and displays](capture-curtain.md) while retaining the rest of the composition. Capture and audio continue. Wait for the applied status before changing private content.

To [freeze one use of a capture](capture-holds.md), open **采集画面定格** during a local scene show. The worker continues observing the underlying window, display or camera for source loss.

同一房间或独立工作台内，多个图层可复用一个窗口、显示器或摄像头视频流。采集进程按来源启动，只有通过双向验证的订阅者才会触发设备采集。摄像头的分辨率上限与帧率在订阅端处理，不需要为两种参数分别打开摄像头。预览和节目中的同一来源可共享实例，音频输入另行管理。

Windows 使用本机命名管道，Mac 使用用户私有目录下的 Unix 域套接字。Mac 端验证目录与连接双方所属用户，用文件锁选出一个采集进程。只对已确认拒绝连接的遗留套接字执行回收，遇到正在使用的端点、普通文件或符号链接时停止。IPC 地址使用不透明摘要。场景包不保存这些地址、设备标识或连接凭据。

最后一个订阅释放后留有约 350 毫秒的短时重接窗口。若在此期间正常播出仍在使用来源，采集会继续。窗口自检需要同时保留程序目录中的桌面和媒体进程文件。它使用无推流目标、无录像、无音频的后台节目，不保存画面。完成后检查 JSON 中的 `shared`、`reattached`、`released`、`background_frames` 和 `detached_ms`。

## 采集统计与复盘

在草稿中选择具体的摄像头、窗口或显示器后展开「预览采集统计」。本机场景开始输出后，在旧房间中控或独立工作台的「节目监看」展开「节目采集统计」。两者分别记录各自从采集端取得的帧。修改场景或解除预览绑定不会改变在播端的记录。查看和复制统计不会启动新的采集，也不会把图像写入报告。

| 读数 | 怎样解释 |
|---|---|
| 可用次数 | 取样时能取得有效画面的次数及总取样次数。重复使用静止画面仍算可用。 |
| 更新次数与更新率 | 取得新帧对象时计一次更新。约每 2 秒更新一次速率，重新可用后重算。静止的窗口或显示器可能连续显示 0 次更新。不能用这个数判断硬件标称帧率或平台播放帧率。 |
| 首次见到画面 | 以本段第一次取样为起点，预加载、授权与系统初始化可能更早发生。节目端在开播前已取得来源时可以为 0 ms。 |
| 最大取样间隔 | 两次观察之间的最长时间。预览侧受窗口绘制影响，节目侧受本机处理负载影响。没有取样的时段无法证明来源始终健康。 |
| 中断与恢复 | 已有画面后失去可用帧才开始统计中断。连续多个缺帧只算一次，重新可用时记一次恢复。窗口最小化、尺寸变化、超时、设备重连等可触发。重新收到画面不会自动解除整场静音保护。 |
| 尺寸和实例变更 | 比较前后两次可用帧的像素尺寸、可取得的采集实例标记。没有标记时不推断实例是否变化。不会在统计中保存实例标记本身。 |

所有读数都在图层延迟缓冲和视频合成之前取样，按场景和图层分别计算。同一摄像头复用到两个图层时各有一份统计，不要相加当作设备失联次数。切换到新的节目版本会开始新的一段。转场起点开始跟踪新场景，旧场景不再重复计入。前台画面处于备用时，后台主场景仍可记录设备恢复。

点击「复制采集统计」可取得当前栏的 JSON。包含版本、系统、架构、统计位置、场景和图层编号、来源类型、归类状态及读数。无需附上窗口标题、截图或设备标识。

下播后到「场次与录像」或「场次记录」展开「视频采集复盘」。合计对每一段只取最新记录，列表展示最近 200 段。JSONL 诊断保留所有已写入的 `kind=video_input` 事件，按 `start_48k`、场景编号和图层编号区分各段。事件时间 `sample_48k` 使用节目时钟，中断时长采用本机单调时钟。每段保留首次观察、节目分钟边界与结束汇总，每个图层每个节目分钟最多单独记录 8 次可用性变化，超过的次数仍计入累计值，并在 `suppressed` 中累计。程序被强制结束时可能缺少尾段。未收到结束汇总、写入队列丢失或不可读的记录均需另行核实。

### Find the longest capture intervals

Open **视频采集复盘** in **场次与录像** or **场次记录**. **全场最长区间** selects the longest recorded interruption, near-black picture and unchanged sample independently across all takes and layers. A take older than the 200 most recent detail rows can still appear here. **复制采集复盘** copies the summary as text with scene and layer numbers. Individual takes show their own intervals below.

- Programme positions use the 48 kHz clock. Durations use elapsed time observed locally. Delayed or skipped polls can make the two differ. Positions precede source delay, masking and composition. A recording may start later or span multiple files.
- Loss starts on the first missing poll after a picture was available. It runs through the recovery poll or the last missing poll observed. Waiting for the first picture does not count. Black and unchanged intervals end at the last matching sample. A static slide can remain unchanged for an entire show.
- The first equal peak within a take wins. Across takes an equally long timed record takes precedence over an older format without positions. Otherwise the most recently reported take wins. Unfinished sessions and dropped events give partial results.

The optional `peaks` object in each `video_input` event contains `loss`, `black` and `unchanged` when a positive duration has been measured. Each holds `start_48k` and `end_48k` within the reported take. Unavailable legacy times remain blank. The existing event limit is unchanged. Use matching desktop and worker builds. Older readers with strict schemas may mark these new entries unreadable.

### Open matching recording segments

After the session ends, expand **定位全场最长区间的录像** or **定位本段录像**. Each row identifies the recording list number, attempt, part, orientation and file-local interval. **仅部分重叠** means the file contains only part of the observed interval. An interval can cross a split, a pause or a new recording attempt.

- In MP4, **查看起点** and **查看终点** open the silent frame inspector at the first and last matching picture. The player checks file size and reads the current revision. Keep the original file in place. Size alone cannot identify a replacement with identical length.
- For FLV, use **复制录像路径** and seek to the shown time in a local player. Milliseconds follow the original FLV time base.
- The matched picture shows what the recorder received at that programme position. Source delay, a held frame, effects, standby or a clean recording may change what is visible. Compare the neighbouring frames in the inspector.

The worker carries the programme sample through the video queue. It seals a clock only for a complete segment that starts with a native keyframe and has consecutive, matching 25 or 30 fps timestamps throughout. The first and last positions are inclusive. No file time is inferred across a pause, missing picture, expired segment, upstream RTMP input or older journal. The recording report exports only numeric `programme_clock` data for matched segments. Original paths remain local.

### Check an input under the overlays

Open **预览采集统计** in the editor or **节目采集统计** in the programme monitor. A camera can keep sending fresh frames of the same picture. Look at **取样未变** for elapsed time and **期间更新** for the number of additional frames received during that interval. Zero additional frames can be normal for a static window. **近黑** tracks a continuous dark interval even if the sampled levels fluctuate.

**来源提醒** is off by default. Select **仅近黑** for slides, or **近黑或未变** for moving subjects. Set a threshold of 3, 5, 10 or 30 seconds. This applies to all layers listed in that panel. A matching layer appears below the heading even when the statistics are collapsed. Preview and programme use separate local settings. The banner reflects the latest reported reading, so an existing interval can trigger immediately. It clears when the reading recovers or is lost. Closing the application discards the settings. No new source is opened and no automatic take, mute or standby action follows.

The [same sampling grid as output alerts](picture-watch.md#how-the-check-works) examines an input **before** video delay, cropping, privacy masks, filters and overlays. Even a change outside the visible crop can reset the still timer. Small changes between points can be missed. A new binding or take starts a new series. A missing frame, a producer or size change, or a gap over one second between polls breaks both intervals. The timers use local monotonic time. An unchanged frame object advances time without another grid scan.

Copied readings and session history use the optional `content` object. It contains counts of sampled changes and repeated updates, near-black state, current spans and peak durations in milliseconds. **视频采集复盘** shows peaks for each series, including those that ended during an outage. Samples stay local to the tracker. No pixels, image fingerprints or device identifiers enter the measurements. Older history without these fields remains readable.

### 用专用测试窗口复验

以下测试仅采集自己创建的窗口，不访问摄像头、麦克风或其他应用。Windows 上准备好 FFmpeg 和 FFprobe，使用一个新的结果目录。以下测试生成一组短录像、回环收流文件和脱敏诊断，核对后可清理该目录。

```powershell
cargo build --release --locked -p orange-media-worker -p orange-avatar-worker
$env:ORANGE_TEST_PROGRAM_WORKER = (Resolve-Path target/release/orange-media-worker.exe).Path
$env:FFMPEG_BIN = (Resolve-Path target/interop/tools/ffmpeg/ffmpeg-9.0.2-essentials_build/bin).Path
$env:ORANGE_TEST_NATIVE_EVIDENCE = (New-Item -ItemType Directory -Path "target/interop/inputs-$([guid]::NewGuid())").FullName
cargo test --workspace --locked --test interop -- capture:: --ignored --nocapture --test-threads=1
if ($LASTEXITCODE) { throw "采集测试未通过" }
node tools/test-support/video-input-report.mjs $env:ORANGE_TEST_NATIVE_EVIDENCE
```

[本机专用窗口的采集报告](evidence/windows-0.2.59-inputs.json)只覆盖 Windows 上的测试窗口和本机接收器。真实摄像头、物理显示器和 Mac 需要分别测试。

## 实机验收记录

当前开发机可验证 Windows 自检与共享状态逻辑。Mac 用户界面、设备和权限必须在实际 Mac 上另测。使用已获同意的测试来源，每台机器记录应用版本、系统版本、架构、显示比例、设备型号、实际尺寸与耗时，保存自检 JSON 和异常结果。不要把私人窗口截图加入公共记录。

| 实机操作 | 需要核对 |
|---|---|
| 首次启动、取消选择 | 未主动选择前没有获取图像。加载途中取消后，迟到结果不会自动绑定。 |
| 拒绝、重新授权、撤权 | 分别检查摄像头和屏幕录制。其他图层正常，撤权后无旧画面，恢复权限后可以重选。 |
| 窗口静止、移动、遮挡、缩放、最小化、关闭 | 静止画面不丢失。窗口移动、缩放后画幅正确，失效后不会显示另一窗口或显示器。 |
| 多显示器、不同缩放比例、拔插与睡眠唤醒 | 核对实际显示器身份与比例，断开后无自动替代。 |
| 摄像头多设备、同型号拔插、切换采集上限 | 仅打开明确选中的视频源。核验颜色、方向、输出规格和相机指示灯。 |
| 全部解绑、撤销、导入新场景 | 所有草稿都没有已解除的绑定，导入后不能自动访问设备。 |

[场景编辑与 Mac 原生构建](scene-studio.md) · [开发记录](progress.md)
