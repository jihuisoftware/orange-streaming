# 独立编辑器的媒体解码与试听

## 操作

用「独立场景制作 → + 视频 / 音乐」选取素材。Windows 使用 Media Foundation，Mac 开发路径使用 AVFoundation。视频输入为带视频轨道的 MP4，音频输入可选 WAV、MP3、M4A。能否解码还取决于本机解码器和文件内部编码。

预览默认静音。图层属性里的「送入监听」决定哪些素材能进入试听混音。点击「试听素材」才会尝试打开默认输出，初始试听音量为 40%。电平条显示试听音量调整前的混音峰值，点「停止试听」可关闭输出。试听音量与素材音量相互独立。暂停、重新播放、静音、变更轨道去向时丢弃已经排队的旧声音。改变场景或换文件后要重新开启试听。

隐藏视频画面仍可能保留声音。若需静音应直接关闭素材声音。直播采集系统音频时，播放器或耳机输出可能进入正在播出的节目。建议在开播前完成试听。试听操作不会启动推流、录制或语音识别。需要保存声音时可在[独立调音台](sound-desk.md)中单独开始试录。

## Check the installed decoders

From the Windows room overview or independent studio, open **本机试录 10 秒** and select **检查素材解码**. The check runs independently of the ten-second recording. It uses the installed scene player and four built-in calibration samples. It opens no user files or devices and creates no session, recording or network output. The operator can cancel, retry from the settings screen or save a JSON report to a new file.

| Sample | What a pass means |
| --- | --- |
| MP4 | The decoder supplied the expected 320 × 180 color bars and audio pulse. |
| MP3 and M4A | Both channel tones survived downmixing and conversion to 48 kHz. |
| WAV | The player reproduced both levels of a known mono PCM signal. |

Each check reads 35 programme blocks and verifies a restart at the beginning. A failed format has its own row. If the result says preloading failed, check the operating system's media components and try again while idle. A storage or release error calls for checking the temporary folder and its permissions. The report identifies the format, failure category, elapsed time, sample count, peak and picture count. It contains no local paths or audio. Successful calibration does not prove compatibility with every file using that extension. Preview the actual sources before publishing.

From a Windows portable directory run `orange-streaming.exe --check-media NEW_REPORT.json`. On Mac use `"Orange Streaming.app/Contents/MacOS/orange-streaming" --check-media NEW_REPORT.json`. The CLI refuses existing reports. If the destination is writable, failed sample checks also produce a report and exit with a nonzero status. The [package check](../tools/test-support/installed-media.mjs) verifies the build version, architecture and all four outcomes.

## Deep local folders on Windows

The 0.2.191 beta handles deep local folders when importing scene images, clips and subtitle files. A short source name can produce a much longer library path because the copy uses its complete content digest. If a previous import failed, choose the original again. Existing files can be reopened without changing the room or scene format.

If the Windows temporary folder itself has a long absolute path, scene imports stage images in that configured folder. Ensure it exists and is writable.

The player uses a native Media Foundation byte stream for long local paths. It can also retry through the local stream after the normal URL reader fails to open a file. The same reader supports posters, native playback, seeking, alignment checks and review of completed recordings. This does not install additional codecs.

For scene packages, templates, replays, highlights, stills and recovery copies, the writer stages the new data on the destination volume. The generated Windows path prefix stays internal. History keeps the operator's original directory. Exclusive exports continue to refuse existing files. File system component limits, write permissions, recording reserves and the application's directory length checks still apply. Support in external editors and network shares must be verified separately.

### Reproduce on a Windows host

Run the [native media cases](../crates/capture/tests/media/paths.rs) with Windows Media Foundation. They use nested local folders, Unicode, spaces, a percent sequence and a number sign. The recording test below uses a disposable profile, the matching packaged worker and the native player. It does not connect to an external channel.

```powershell
cargo test --locked --workspace --test media -- paths:: --test-threads=1
$env:ORANGE_TEST_MEDIA_WORKER = (Resolve-Path target/portable-0.2.191/orange-media-worker.exe).Path
$env:ORANGE_OUTPUT_TEST_HOME = (New-Item -ItemType Directory -Path (Join-Path $env:TEMP ([guid]::NewGuid().ToString()))).FullName
$env:LOCALAPPDATA = $env:ORANGE_OUTPUT_TEST_HOME
cargo test --locked --workspace --bin orange-streaming -- --ignored --exact --nocapture --test-threads=1 production::tests::clean::replay::paths::deep_recording_directory_supports_replay_remux_recovery_and_silent_highlights
```

## 共享规则

- 两个平台通过相同的素材校验和场景描述打开文件。每个输入独立解码，队列最多缓存三个音视频块。节目时钟以 48 kHz 采样点计时，25 fps 的草稿每次前进 1,920 点。相同时间的界面重绘只恢复纹理，不重复送出一段声音。
- 音频转换为 16 位单声道。输入采样率支持 8–192 kHz，1–16 声道。音轨与画面按各自时间戳对齐。循环边界不满一帧时，在同一声音块中衔接下一轮。重新播放会丢弃旧代次数据。
- Mac 的 [AVAssetReaderTrackOutput](https://developer.apple.com/documentation/avfoundation/avassetreadertrackoutput) 读取本地素材。限制文件引用，只允许容器内的数据。图像按 32 位 ARGB 读取，锁定期间核对尺寸、行跨度与可用长度，再复制成 RGBA。按视频轨道方向处理 90 度整数倍旋转和镜像。缩放或斜切矩阵会提示转换素材。
- 独立试听在单独线程写入设备。Windows 使用 WASAPI，Mac 使用 AVAudioEngine。投递队列上限三个声音块，过期或积压的声音被丢弃，不让设备写入阻塞画面。该时限不代表实测扬声器延迟。直播房间仍按原有节目混音设置工作。

## 复验媒体文件

[校准视频](../crates/capture/tests/media/pulses.mp4) 使用本项目生成的 25 fps 测试色条和同步提示音，保留音轨并将画面缩放至 320 × 180。18.56 秒的视频包含预设同步、声音晚 200 毫秒、声音早 200 毫秒三种情况。检测到约 200 毫秒的案例用于核对算法灵敏度，不能用来推断软件直播的音画偏差。

[MP3](../crates/capture/tests/media/stereo.mp3) 和 [M4A](../crates/capture/tests/media/stereo.m4a) 由本地合成器生成。输入为 44.1 kHz 双声道，左声道 440 Hz，右声道 660 Hz。测试取解码后一秒钟的 48,000 点，核对两个频率均可检测，并用 1,250 Hz 作对照。WAV 循环测试在内存构造波形。这些测试不会打开系统声音设备。

在 Windows 源码根目录运行下列命令。Node.js 只用于生成附带校准片的离线页面。

```powershell
$env:ORANGE_NATIVE_MEDIA_REPORT = (New-Item -ItemType Directory -Path ("target/native-media-" + [guid]::NewGuid().ToString("N"))).FullName
cargo test --locked -p orange-capture --test media -- --test-threads=1
cargo test --locked -p orange-streaming --bin orange-streaming audition::
node tools/test-support/native-media-report.mjs $env:ORANGE_NATIVE_MEDIA_REPORT
```

打开报告目录内的 `media.html`，可按测量点回看。数值取自系统解码器的原始时间戳，浏览器提供回放。另可在编辑器底部展开「检测 MP4 音画同步」打开上述测试片，复验快检、完整检测和取消。该算法用于全屏测试信号，不能检测普通节目或识别相差整秒的错位。

Mac 上的 [构建脚本](../packaging/macos/build.sh) 会在打包前运行同一组用例，并将 `sync.json`、`movie.json`、`stereo.mp3.json`、`stereo.m4a.json` 复制到本次构建的 `media` 目录。可用同一个报告脚本生成回放。保留真实系统和架构信息，不以目标检查结果替代 Mac 端运行。

## 仍需现场验证

使用耳机从低音量起试听，检查默认设备切换、拔出、睡眠唤醒、长时间播放、不同声道布局和真实扬声器延迟。Mac 还要用原生构建打开本机拍摄的横竖屏视频，核对方向和声音，再与 Windows 往返交换场景。测试完成前不要将原生运行、设备回放或直播端到端同步列为通过。
