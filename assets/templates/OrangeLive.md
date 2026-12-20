# 小橘直播间示例

[OrangeLive.orange-scene](OrangeLive.orange-scene) 是工作台内置的无声绿幕示例。适用于 Orange Streaming 0.2.15 及以上版本。点击「直播中控 → 场景制作 → 添加绿幕示例」即可使用。也可通过「导入场景包」选择该文件。两种方式都会追加新场景。

本模板使用项目原创角色[小橘](../characters/orange-duck/character.json)制作三秒绿幕循环视频。示例包含星空和渐变背景图、绿幕视频、色块及三个可编辑文字图层。系统中文字体由运行机器提供。视频自带眨眼和招手动作，属于预录素材，不会回答问题。实时主持请在场景中添加虚拟形象。

选中「视频 #3」展开「图层效果」。横屏图层打开水平镜像，竖屏保留原方向。点击「关闭」可以看到原始绿幕视频。修改抠像设置后，先在本地预览中查看轮廓，再决定是否切到直播。

## 维护与验证

生成方法位于[绿幕场景联调测试](../../apps/media-worker/tests/interop/effects.rs)。在具备 Windows 媒体组件、中文字体、FFmpeg 与 FFprobe 的开发机上，从项目根目录运行以下命令。测试仅向两个 127.0.0.1 端口推流并在临时目录中录制。

```powershell
cargo build --release --locked -p orange-media-worker
$env:ORANGE_TEST_PROGRAM_WORKER = (Resolve-Path target/release/orange-media-worker.exe).Path
$env:ORANGE_TEST_NATIVE_EVIDENCE = (New-Item -ItemType Directory -Force target/interop).FullName
cargo test -p orange-media-worker --locked --test interop -- effects:: --ignored --nocapture --test-threads=1
```

输出目录 `target/interop/effects-*` 中有生成的场景包、原始绿幕视频、两个画幅的预览与收流文件、MP4 录像及验证报告。编码器版本可能影响文件字节。更新内置模板时应在核对后替换场景包并重新编译桌面程序。
