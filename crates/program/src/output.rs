use url::Url;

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
