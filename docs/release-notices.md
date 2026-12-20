# 组件清单与角色署名

在 Windows 主窗口或独立场景制作打开「关于与许可」。查看当前应用版本、目标平台和内置角色署名，按名称、版本号或许可标识筛选，点选组件后展开具体文件。界面字体可搜 `epaint_default_fonts`。查看资料不需要网络，也不会打开聊天室、采集设备或模型。

Windows MSI 安装目录、节点 ZIP 根目录和 Mac 应用的 `Contents/Resources` 各自包含两份资料。

- `THIRD-PARTY-NOTICES.txt` 包含内置角色署名、依赖的 Cargo 许可声明和对应文本。相同文本仅保存一份，可按 SHA-256 查找。部分条目标注了需要复核的来源。
- `components.json` 使用项目格式 `orange-components/1`。记录发行版本、包类型、构建目标、根程序、依赖版本、启用的特性、注册表包摘要、声明文本引用、角色包摘要及完整文本文件摘要。附带的字体记录原文件摘要。启用 SQLite 内置构建时记录头文件中的版本和声明。

普通源码构建只生成程序，默认不会在可执行文件旁生成这两份资料。清单缺失时可继续制作和播出。正式包需要用完整文件复核，不能以开发目录中旧版本的资料替代。

## 清单的范围

按发行包分别运行 [Cargo tree](https://doc.rust-lang.org/cargo/commands/cargo-tree.html) 的 `normal,build` 依赖图，用 [Cargo metadata](https://doc.rust-lang.org/cargo/commands/cargo-metadata.html) 找到相同目标下对应的包、清单和声明，再匹配 `Cargo.lock` 的注册表 SHA-256。保留同名不同版本，合并同一版本的特性。排除工作区本身和仅用于测试的依赖。构建工具及过程宏在内，数量不能直接解读为装机后的动态库数量。该范围按 Cargo 声明计算，不能证明每一行代码都链接进了最终二进制，也不涵盖所有传递的非 Rust 代码。

| 构建选项 | 程序范围 |
|---|---|
| `windows` | Windows x64 桌面、媒体、角色、团队服务及 MSI 内嵌的安装检查模块 |
| `node` | Windows x64 媒体、角色、团队服务 |
| `aarch64-apple-darwin` | Apple 芯片桌面、媒体、角色 |
| `x86_64-apple-darwin` | Intel Mac 桌面、媒体、角色 |

清单从内置角色包读取作者与使用说明。Seed-san 的单独署名、许可链接和使用条件见[角色格式](../packaging/windows/character-formats.md)。设备驱动、系统字体和系统声音、另行安装的模型、用户导入的素材、外部平台及测试用 FFmpeg 不随上述清单一并确认。

## 缺失声明的处理

优先从所选版本的 crate 根目录读取许可、版权及声明文件。没有根文件时只采用[按名字和版本登记的补充表](../packaging/notices/supplements.json)。[来源表](../packaging/notices/sources.json)保存上游地址和项目内文本的 SHA-256。构建时不下载补充文本。遇到未登记的新版本、无法核对的来源、缺少摘要或补充文件发生变化会终止打包。更新依赖时需同步检查补充记录。文本按 UTF-8 和 LF 保存，MIT 标准参考文件去掉了行尾空白。

- Windows 清单的 `hexf-parse` 使用项目声明对应的 [CC0 标准文本](../packaging/notices/cc0.txt)。需复核声明与实际分发文件。
- Mac 的 `block` 和 `dispatch` 缺少独立上游文本，暂列出 Cargo 作者和 [MIT 标准参考](../packaging/notices/mit-template.txt)。标准文本中的占位符保留，不能据此推定具体作者或年份。部分较新的 objc2 系列同时列出[上游说明](../packaging/notices/objc2.txt)和标准参考，发行前需逐包复核作者声明、SDK 绑定及实际分发范围。
- 内置角色和四种界面字体另有自己的署名。正式发布前还须复核第三方内容、语音、模型和实际部署的许可范围。清单生成及校验通过只说明技术检查结果。

## 构建与核对

在有对应 Cargo 依赖缓存的工作区根目录运行下列命令。每次生成请选择新的目录。将 `windows` 替换为上表其他选项可单独核对相应目标。

```powershell
cargo xtask notices windows target/notice-check/windows
node tools/test-support/release-notices.mjs target/notice-check/windows windows
cargo test --locked -p xtask --bin xtask notices::tests
cargo test --locked -p orange-streaming --bin orange-streaming notices::tests
```

第二条命令独立读取锁文件和目标依赖图，逐项检查包数量和版本、注册表摘要、文本引用及文本摘要、角色署名、字体和 SQLite 收录范围，同时检查工作目录和当前用户目录没有出现在清单中。Mac 的交叉生成需要在 Mac 上复核实际打包结果。

`cargo xtask package-windows` 和 `cargo xtask package-node` 会自动生成当前版本的资料。Windows 可在完整解包目录运行 `.\orange-streaming.exe --check-notices`，退出码 0 表示应用能读出对应版本和目标的清单并核对声明摘要。此命令不启动界面、不写用户资料。Mac 原生构建脚本在签名后调用同一入口。正式发布仍需[验证发行签名](release-signing.md)。

可将 `ORANGE_TEST_COMPONENT_DIR` 设为与当前目标匹配的已解包程序所在资料目录，运行下列界面测试。测试会按名称筛选，模拟选中字体包并展开署名。

```powershell
cargo test --locked -p orange-streaming --bin orange-streaming notices::tests::installed_credits_allow_filtering_and_opening_notices -- --ignored --exact
```
