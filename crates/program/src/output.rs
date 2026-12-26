use url::Url;

#[derive(Clone, Copy, Default, Debug, PartialEq, Eq, serde::Deserialize, serde::Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Platform {
    #[default]
    Custom,
    Youtube,
    Twitch,
    Bilibili,
    Douyin,
}
impl Platform {
    pub const ALL: [Self; 5] = [
        Self::Custom,
        Self::Youtube,
        Self::Twitch,
        Self::Bilibili,
        Self::Douyin,
    ];
    pub fn key(self) -> &'static str {
        match self {
            Self::Custom => "custom",
            Self::Youtube => "youtube",
            Self::Twitch => "twitch",
            Self::Bilibili => "bilibili",
            Self::Douyin => "douyin",
        }
    }
    pub fn name(self) -> &'static str {
        match self {
            Self::Custom => "自定义",
            Self::Youtube => "YouTube Live",
            Self::Twitch => "Twitch",
            Self::Bilibili => "哔哩哔哩",
            Self::Douyin => "抖音",
        }
    }
    pub fn studio_comments(self) -> bool {
        matches!(self, Self::Youtube | Self::Twitch)
    }
    pub fn instructions(self) -> &'static str {
        match self {
            Self::Youtube => "使用直播控制室为本场给出的 RTMPS 服务器与直播码。",
            Self::Twitch => "选择 Twitch 为该频道推荐的接入服务器，填入频道推流码。",
            Self::Bilibili => "使用该账号本场获准使用的服务器地址和串流密钥。",
            Self::Douyin => "使用该账号的直播后台提供的推流信息。部分账号只开放官方开播工具。",
            Self::Custom => "可连接本机接收器或填写自定义 RTMP(S) 地址。",
        }
    }
}

/// Only explicit loopback addresses. No DNS lookup or claims about platform ownership.
pub fn is_loopback(host: &str) -> bool {
    host.eq_ignore_ascii_case("localhost")
        || host
            .trim_matches(['[', ']'])
            .parse::<std::net::IpAddr>()
            .is_ok_and(|addr| addr.to_canonical().is_loopback())
}

pub fn server_url(server: &str, stream_key: &str) -> Result<Url, &'static str> {
    let mut url = Url::parse(server).map_err(|_| "invalid output server URL")?;
    if !matches!(url.scheme(), "rtmp" | "rtmps")
        || url.host().is_none()
        || !url.username().is_empty()
        || url.password().is_some()
        || url.fragment().is_some()
        || url.query().is_some()
        || url.path().trim_matches('/').is_empty()
        || stream_key.is_empty()
    {
        return Err("expected RTMP(S) server/application and a separate stream key");
    }
    let path = url.path().trim_end_matches('/').to_owned();
    url.set_path(&path);
    if matches!(
        (url.scheme(), url.port()),
        ("rtmp", Some(1935)) | ("rtmps", Some(443))
    ) {
        url.set_port(None).map_err(|_| "invalid server port")?;
    }
    Ok(url)
}
