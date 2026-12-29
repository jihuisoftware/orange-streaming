# 发行签名与验证

当前 Windows 内测包未签名，Mac 默认构建只做本机临时签名。下面的发行入口仅供已获授权的发布人员使用。共享给用户之前，还需在目标系统验证签名、安装、权限、升级、还原和真实播出。[全部放行条件](release-status.md)

## Windows x64

### 本机打包与版本隔离

Windows MSI、节点 ZIP、免安装目录和签名构建使用继承 release 参数的 `packaging` 配置，编译结果位于 Cargo 目标目录下的 `packaging`。打包命令在同一目标目录内按顺序执行，避免一条命令复制文件时另一条命令更新同一组程序。正在运行的开发版 `target/release` 和先前的免安装目录不会被这些打包命令更新。这个保护范围不包括手工覆盖文件或直接调用 `cargo build --release`。

需要同时生成桌面安装包、免安装目录和团队节点包时，请使用[内测版打包与核对](windows-beta.md)中的 `cargo xtask package-beta` 和 `cargo xtask verify-beta target`。这两条命令适用于未签名内测包。正式发布请按下方流程签名。

执行 `cargo xtask package-portable` 生成 `target/portable-0.2.181`。四个程序、五份操作手册和两份组件声明经核对后，连同 `portable.json` 一次性发布到新目录。若同名目录已存在则停止，保留原件。可将 `CARGO_TARGET_DIR` 指向其他目录以另建同版本副本。

使用同版本 `cargo xtask verify-portable 目录路径` 核对文件名、大小、SHA-256、组件清单和声明摘要。校验器不执行待检查的程序，也不根据清单里的路径读取其他文件。此检查能发现本机副本与随附清单的差异，无法证明发布者身份。正式对外发行仍需走下方签名与发布者验证。

### 使用中的安装目录

0.2.63 起，Windows MSI 在 [InstallValidate](https://learn.microsoft.com/en-us/windows/win32/msi/installvalidate-action) 之前调用[内嵌的 DLL 检查](https://learn.microsoft.com/en-us/windows/win32/msi/custom-action-type-1)。检查范围是安装程序解析出的本地目标目录与原登记目录中的四个程序。通过 [Restart Manager 文件登记](https://learn.microsoft.com/en-us/windows/win32/api/restartmanager/nf-restartmanager-rmregisterresources)与[占用查询](https://learn.microsoft.com/en-us/windows/win32/api/restartmanager/nf-restartmanager-rmgetlist)判断是否仍在使用。检查模块不读取房间资料，不调用关闭或重启操作。MSI 同时配置 [DisableShutdown](https://learn.microsoft.com/en-us/windows/win32/msi/msirestartmanagercontrol)。

- 检测到占用时记录 `OrangeInstallGuard busy`。请先按[操作指南](../packaging/windows/studio.md#安装程序提示正在使用)停止相关工作，再重试。检查失败时记录 `OrangeInstallGuard unavailable`。静默安装遇到这两种情况都会失败。错误码 1603 也可能有其他原因，排查时需核对日志中的具体标记。
- 未检测到占用时记录 `OrangeInstallGuard clear`。检查只反映当时的状态，安装期间不要重新启动程序。手工复制的节点包、其他目录的便携副本以及直接运行旧版卸载程序需单独安排维护。
- 对未签名开发包运行 `verify_packaged_release_without_installing`，会比较 Binary 表中的 DLL 与构建文件，并检查操作类型、执行顺序、关闭策略及 11 份安装文件。此测试要求包位于工作区的 `target/installer`，环境变量 `ORANGE_TEST_MSI_CURRENT` 指向该包。

以下专项演练会实际安装、升级、还原、回退和卸载测试产品。仅在没有现存安装、安装注册项、快捷方式或运行中节目的独立 Windows 测试账户执行。两版 MSI 和配套的 SHA-256 文件须来自可信构建。设定 `FFMPEG_BIN` 后还会解码两段录制。如果测试失败，请先检查 Windows 已安装应用和试验日志再处理临时目录。请勿将安装日志作为脱敏诊断上传。

```powershell
$env:ORANGE_TEST_MSI_PREVIOUS = (Resolve-Path target/installer/OrangeStreaming-0.2.178-x64.msi).Path
$env:ORANGE_TEST_MSI_CURRENT = (Resolve-Path target/installer/OrangeStreaming-0.2.181-x64.msi).Path
$env:ORANGE_TEST_PER_USER_INSTALL = '1'
cargo test --locked -p xtask --test windows_msi per_user_install_upgrade_and_reinstall -- --ignored --exact --nocapture --test-threads=1
```

### 核对升级前后的资料

在资料管理里选择备份，查看[还原内容预览](../packaging/windows/studio.md#还原前核对内容)。也可以用新版程序执行 `--inspect-backup 备份目录 新报告.json`。它会先完整校验，再向备份文件夹以外的新文件写入统计，不会覆盖已有报告。备份清单仍使用版本 1。可识别轮播设置的版本会复核每份设置并统计与场景版本不符的列表。含随场卡片的备份至少需要 0.2.104。含卡组但没有随场卡片的备份至少需要 0.2.103。仅含场景轮播的备份至少需要 0.2.98，使用新增转场时至少需要 0.2.101。摘要不用于证明备份可信，恢复前仍需核对来源和系统用户。

安装测试使用合成资料。录制阻止升级和卸载期间，额外记录两个分段的大小、内容摘要和对应的场次。操作后通过只读查询核对场次和完整录像条目，并重新计算已知测试文件的摘要。不会读取数据库里指向未知位置的文件。演练还会核对单独保存的目标在升级后仍可读取，备份还原时只保留在被另存的原资料中。

出现耗时过长的情况时，查看测试输出的 `Installer phase`。每个主要步骤记录开始和返回，阻塞期间每 20 秒提示当前步骤及累计耗时。命令行试录以 180 秒为限，固定样本的资料操作为 90 秒，独立解码为 60 秒。测试只会停止自己启动的超时子进程，不会为继续安装而结束正在播出的程序。托管机上的整段安装验证限时 15 分钟，超时计为未通过。以上限制只用于安装回归。

### 先验包，再安装

从可信的同版本源码运行验证工具。使用独立可信渠道取得发布者证书指纹，不能从待安装文件或随附的说明中读取指纹。验证需要 Windows SDK 的 x64 SignTool 和 Windows PowerShell 5.1。检查本机 `signtool verify /?` 支持 `/sha1`、`/tw` 和 `/all`。本次开发使用 SDK 10.0.26100.0。

在环境变量 `ORANGE_SIGNTOOL` 中指定可信的 `signtool.exe` 绝对路径。将公开证书的 40 位十六进制指纹填入 `ORANGE_SIGN_CERT_SHA1`，不带空格。运行以下命令，参数为包含 `OrangeStreaming.cat` 和 `files` 的完整目录。验证无需私钥或时间戳服务配置。

```powershell
cargo xtask verify-windows-signed .\target\installer\signed-0.2.180-x64
```

仅在命令成功退出并显示版本正确后使用同一目录中的包。缺文件、多文件、发布者不符、未签名、缺时间戳或校验失败时停止。请在受控的本机目录操作，防止验证期间或验证后文件被替换。证书更新后先从可信渠道重新确认指纹。不要关闭系统信任检查。

### 生成签名发行目录

1. 准备已审核的源码、WiX、上述 SDK 和代码签名身份。签名操作选择当前 Windows 用户 `My` 存储中与指纹对应的证书。不要把私钥、PFX、密码或访问令牌放入仓库或构建参数。
2. 设置上述两个变量。再将 `ORANGE_TIMESTAMP_URL` 设为获准访问的 RFC 3161 HTTPS 时间戳服务。仅接受域名与简单路径，无用户名、密码、端口、查询串和片段。该步骤会使用签名身份并向时间戳服务发起请求。
3. 执行 `cargo xtask package-windows-signed`。同版本输出目录已存在时停止。完成后在独立环境按上节复核。向安装人员交付整个 `signed-版本-x64` 目录，不能只交付 ZIP 或校验文件。

四个程序和内嵌的安装检查 DLL 仅在暂存区签名。指纹用于选证书和验证发布者，文件与时间戳摘要使用 SHA-256。[SignTool 命令与退出码](https://learn.microsoft.com/en-us/windows/win32/seccrypto/signtool) 中的警告也会导致构建失败。安装包使用[内嵌 CAB](https://learn.microsoft.com/en-us/windows/win32/msi/digital-signatures-and-windows-installer)，签名 MSI 后用 WiX 复核四个内嵌程序和 Binary 表中的检查 DLL。节点包使用同一批签名程序，重新生成清单并解压逐文件核对。

`files` 内有 MSI、节点 ZIP 和两个同名的 `.sha256` 文件。工具按完整字节流计算校验值，再用 [New-FileCatalog](https://learn.microsoft.com/en-us/powershell/module/microsoft.powershell.security/new-filecatalog) 为两份校验文件创建 SHA-256 目录并签名。验证时同时检查发布者、MSI、完整包摘要和 [Test-FileCatalog](https://learn.microsoft.com/en-us/powershell/module/microsoft.powershell.security/test-filecatalog) 结果。这样即使有人同时替换 ZIP 和散列值也无法通过原目录的校验。成功前不会发布暂存目录。失败时禁止用默认未签名包补位。

## macOS

[默认本机构建](scene-studio.md)不提交公证。正式构建要求原生 Mac 和可用的 Xcode 命令行工具。分别在 Apple Silicon 和 Intel 环境执行。仅在确认有权签名并上传应用至 Apple 后使用以下入口。

- `ORANGE_MAC_SIGN_ID` 为钥匙串中 Developer ID Application 证书的 40 位十六进制指纹。
- `ORANGE_MAC_TEAM_ID` 为 10 位团队标识。
- `ORANGE_MAC_NOTARY_PROFILE` 为预先配置好的 notarytool 钥匙串配置名称，仅含英文字母、数字、点、下划线或短横线。不要传入 Apple 密码或 API 私钥。

```sh
sh packaging/macos/build.sh --distribute
```

脚本依次签名角色进程、媒体进程和应用，检查团队、签名类别、时间戳及[强化运行时](https://developer.apple.com/documentation/xcode/configuring-the-hardened-runtime)。媒体进程和应用声明[音频输入](https://developer.apple.com/documentation/bundleresources/entitlements/com.apple.security.device.audio-input)和[摄像头](https://developer.apple.com/documentation/bundleresources/entitlements/com.apple.security.device.camera)能力，系统授权仍需用户在本机操作。

本机回归通过后，只将应用包压缩提交。按 [Apple 公证流程](https://developer.apple.com/documentation/security/customizing-the-notarization-workflow) 等待 `Accepted`，装订并验证票据，通过签名复核和 Gatekeeper 评估后重新压缩。只分发本次构建目录下 `distribution` 内的 ZIP 和 SHA-256。保留本机 `notary.json` 用于核查。失败时结合钥匙串配置在 notarytool 中查看历史记录，禁止分发工作目录内的应用或试播资料。

## 离线回归

在 Windows x64 开发机运行以下测试。目录测试使用真实 WiX、tar 和 PowerShell，跳过实际签名，替换 ZIP 与校验值后必须被拒绝。Mac 模拟脚本需要 POSIX shell 和一个尚不存在的结果目录。它使用模拟命令，不调用 Apple 服务。

```sh
cargo test --locked -p xtask --bin xtask package::signing
cargo test --locked -p xtask --bin xtask package::signing::tests::offline_catalog_roundtrip -- --ignored --exact
sh tools/test-support/mac-distribution.sh target/mac-sign-test
```

正式放行还需复验可信签名、错误发布者、缺时间戳、签名失效、改包、离线票据及全新系统首次打开。模拟检查不能替代正式签名和公证。
