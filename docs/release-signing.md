# 发行签名与验证

当前 Windows 内测包未签名，Mac 默认构建只做本机临时签名。下面的发行入口仅供已获授权的发布人员使用。共享给用户之前，还需在目标系统验证签名、安装、权限、升级、还原和真实播出。[全部放行条件](release-status.md)

## Windows x64

### 先验包，再安装

从可信的同版本源码运行验证工具。使用独立可信渠道取得发布者证书指纹，不能从待安装文件或随附的说明中读取指纹。验证需要 Windows SDK 的 x64 SignTool 和 Windows PowerShell 5.1。检查本机 `signtool verify /?` 支持 `/sha1`、`/tw` 和 `/all`。本次开发使用 SDK 10.0.26100.0。

在环境变量 `ORANGE_SIGNTOOL` 中指定可信的 `signtool.exe` 绝对路径。将公开证书的 40 位十六进制指纹填入 `ORANGE_SIGN_CERT_SHA1`，不带空格。运行以下命令，参数为包含 `OrangeStreaming.cat` 和 `files` 的完整目录。验证无需私钥或时间戳服务配置。

```powershell
cargo xtask verify-windows-signed .\target\installer\signed-0.2.57-x64
```

仅在命令成功退出并显示版本正确后使用同一目录中的包。缺文件、多文件、发布者不符、未签名、缺时间戳或校验失败时停止。请在受控的本机目录操作，防止验证期间或验证后文件被替换。证书更新后先从可信渠道重新确认指纹。不要关闭系统信任检查。

### 生成签名发行目录

1. 准备已审核的源码、WiX、上述 SDK 和代码签名身份。签名操作选择当前 Windows 用户 `My` 存储中与指纹对应的证书。不要把私钥、PFX、密码或访问令牌放入仓库或构建参数。
2. 设置上述两个变量。再将 `ORANGE_TIMESTAMP_URL` 设为获准访问的 RFC 3161 HTTPS 时间戳服务。仅接受域名与简单路径，无用户名、密码、端口、查询串和片段。该步骤会使用签名身份并向时间戳服务发起请求。
3. 执行 `cargo xtask package-windows-signed`。同版本输出目录已存在时停止。完成后在独立环境按上节复核。向安装人员交付整个 `signed-版本-x64` 目录，不能只交付 ZIP 或校验文件。

四个程序仅在暂存区签名。指纹用于选证书和验证发布者，文件与时间戳摘要使用 SHA-256。[SignTool 命令与退出码](https://learn.microsoft.com/en-us/windows/win32/seccrypto/signtool) 中的警告也会导致构建失败。安装包使用[内嵌 CAB](https://learn.microsoft.com/en-us/windows/win32/msi/digital-signatures-and-windows-installer)，签名 MSI 后用 WiX 复核四个内嵌程序。节点包使用同一批签名程序，重新生成清单并解压逐文件核对。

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
