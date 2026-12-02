# 推流平台与观众评论

## 目的地配置

在桌面「直播中控」为每个目的地选择平台，填写该账号的服务器和推流码。若平台给出完整的 `rtmps://主机/应用/流名`，可以粘贴到密码输入框，点击拆分。签名查询串保留在推流码中。本机房间的目标配置使用当前 Windows 用户的 DPAPI 加密。历史场次会保留当时选择的平台名称。团队执行端线路配置也可以在每个 destination 中填写 `platform`，已有配置沿用自定义目标。

| 平台配置 | 向平台发送节目 | 平台状态与互动能力 | 本项目的实测范围 |
|---|---|---|---|
| YouTube Live（`youtube`） | 从直播控制室复制本场 RTMPS 地址及密钥。 | 可用频道所有者的只读 OAuth 查询自己的视频和活跃聊天室。收到观众文字后，运营人员可以选答。 | 已测本机 HTTP 接口契约、真实模型、数据库和 RTMP 收流。真实频道授权、平台播放器及四小时试播待验。 |
| Twitch（`twitch`） | 使用频道推流码和 Twitch 推荐的接入服务器地址。 | 本版支持地址推流；频道聊天 EventSub 适配待接入。 | 本机通用媒体分发已测，Twitch 账号及观看端待验。 |
| 哔哩哔哩（`bilibili`） | 账号获准第三方推流时，填入该场服务器和串流密钥。 | 直播开放平台的互动接口有独立的项目与主播授权流程。本版尚未接入弹幕接口。 | 真实账号的推流权限、观看端及互动待验。 |
| 抖音（`douyin`） | 账号后台提供第三方推流信息时可配置；地址随账号和场次确定。 | 官方直播互动工具需按适用的产品能力和准入流程接入。本版尚未接入抖音评论接口。 | 真实账号、产品准入与观看端待验。 |
| 自定义（`custom`） | 需要 RTMP(S) 服务器、应用路径和独立的流名。 | 显示发送、等待关键帧及重试等媒体状态。 | 独立回环 RTMP 接收器已验证横竖构图、H.264/AAC、语音和单路故障恢复。公网 RTMPS 与具体服务分别验收。 |

在平台观看端打开本场播放器，核对画面、音频、延迟与单路故障恢复后再登记观看端结果。地址可配置、媒体进程已发包、聊天室可读取和观众可以正常收看是四种不同的观测。[YouTube 编码设置](https://support.google.com/youtube/answer/2853702) · [Twitch 接入说明](https://dev.twitch.tv/docs/video-broadcast/) · [哔哩哔哩直播开放平台](https://open-live.bilibili.com/) · [抖音互动工具接入指南](https://partner.open-douyin.com/docs/resource/zh-CN/live-interactive-tools/introduction/interactive-tools-guide-dycloud)

## 授权一个 YouTube 频道

1. 在自己的 Google Cloud 项目启用 YouTube Data API v3，按项目用途配置 OAuth 同意屏幕，并创建 **Desktop app** 类型的 OAuth 客户端。在可信采集主机通过部署环境提供 `ORANGE_YOUTUBE_CLIENT_ID`。若该客户端配置使用 client secret，一并提供 `ORANGE_YOUTUBE_CLIENT_SECRET`。
2. 在已安装 Orange Streaming 的 Windows 主机上，用将要运行采集器的 Windows 账户执行下例。把路径替换为该账户可写的私有目录中的新文件。授权步骤无需连接团队数据库。

```powershell
.\orange-team-server.exe youtube-authorize 'C:\OrangeStudio\credentials\channel.bin'
```

3. 在同一主机的系统浏览器中打开命令显示的 Google 地址，选择拥有直播视频的频道并同意只读访问。原生助手使用随机端口的回环回调、一次性 state 和 S256 PKCE。成功后把刷新凭据封装在当前 Windows 用户的 DPAPI 文件中。授权码和令牌不会输出到终端。换账号或重新授权时保存到新文件，在采集主机更新配置。
4. 对已经排期的团队场次，设置 `ORANGE_DATABASE_URL` 及 `ORANGE_YOUTUBE_TOKEN_FILE`，再启动采集。下例的两个数字和视频 ID 都要替换，视频 ID 是观看页 URL 的 `v` 参数，不是推流码。

```powershell
$env:ORANGE_YOUTUBE_TOKEN_FILE = 'C:\OrangeStudio\credentials\channel.bin'
.\orange-team-server.exe youtube-chat 1 42 VIDEO_ID_11
```

已有秘密管理服务的部署也可提供 `ORANGE_YOUTUBE_CLIENT_ID` 和 `ORANGE_YOUTUBE_REFRESH_TOKEN`，按客户端配置补充 `ORANGE_YOUTUBE_CLIENT_SECRET`。Windows 授权文件与环境变量两种方式任选其一，配置文件优先。每个进程只为指定团队场次和视频采集；刷新凭据不写入团队数据库。场次进入发送状态后才开始向 Google 请求数据。[Google 原生应用授权](https://developers.google.com/identity/protocols/oauth2/native-app) · [YouTube 视频直播信息](https://developers.google.com/youtube/v3/docs/videos#liveStreamingDetails)

## 在桌面选答

打开「团队工作台」的房间排期，进入正在发送场次的「团队直播中控」，填写执行端已有的本地模型名。YouTube 评论源接入后，中控会显示采集心跳、最近更新时间和待选评论。运营人员可以略过评论，或者选择一条交给角色按本场冻结的知识和商品资料回答。要逐条审核模型回答，在发布房间草稿前启用人工审核。重复选中同一条评论只创建一个模型请求，沿用本场模型额度；只读成员无法选答。

采集器先核对授权频道与视频所有者，然后用官方 `liveChatMessages.list` 读取文字，遵守 `pollingIntervalMillis`。每次将消息和下一页游标在同一个数据库事务中提交。遇到限流会等待，过期访问令牌会刷新；失效游标从当前可读页重建，工作台显示漏读风险。官方初始页仅提供近期消息，长时间断线可能无法补齐。授权或配额错误会显示原因，处理后可恢复读取。已结束的聊天室停止采集。[YouTube 聊天分页接口](https://developers.google.com/youtube/v3/live/docs/liveChatMessages/list) · [消息类型与平台删除事件](https://developers.google.com/youtube/v3/live/docs/liveChatMessages)

每场最多展示 80 条仍可选的近期文字，待选有效期 10 分钟。读取到删除标记或禁言事件时会清除相关文字，并尝试取消尚未领取的选答；已在播放的语音可用中控的打断按钮停止。平台未下发的删除无法即时获知。媒体、账单和审计日志不包含评论正文。选答后，短期内可按内部评论编号核对指令；下播或断开源后服务清理评论内容和游标，备份另按部署方的保留策略管理。

「暂停读取」保留游标。「断开评论源」清除该场评论并使正在返回的旧请求失效。若要撤销应用的频道访问权，请同时在 Google 账户中撤销该应用授权并移除采集主机的凭据。真实试播应记录平台、频道授权范围、观察时间、选答编号、审核结果和观看端音画证据，报告中省略推流码及 OAuth 令牌。
