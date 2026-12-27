use super::{
    Failure, SCENE_MIME, SCENE_TRANSFER_LIMIT, SceneVersion, StatusCode, address, client_for,
    error,
    transfer::{Progress, transient},
};
use reqwest::header;
use sha2::{Digest, Sha256};
use std::{path::Path, time::Duration};
use tokio::io::{AsyncSeekExt, AsyncWriteExt};

fn invalid() -> Failure {
    Failure::message("场景长度、范围或摘要不符，未保存文件")
}

fn interrupted() -> Failure {
    Failure::message("场景下载中断，未保存文件")
}

pub(super) async fn download(
    base: &str,
    key: &str,
    item: &SceneVersion,
    dir: &Path,
    progress: &Progress,
) -> Result<tempfile::NamedTempFile, Failure> {
    if item.bytes <= 0 || item.bytes as u64 > SCENE_TRANSFER_LIMIT {
        return Err(invalid());
    }
    let total = item.bytes as u64;
    let url = address(base, &item.digest)?;
    let etag = format!("\"{}\"", item.digest);
    let client = client_for(&url, Duration::from_secs(1800))?;
    let disk = || Failure::message("场景副本写入失败，请检查权限和剩余空间");
    let temp = tempfile::NamedTempFile::new_in(dir).map_err(|_| disk())?;
    let mut file = tokio::fs::File::from_std(temp.reopen().map_err(|_| disk())?);
    let mut hash = Sha256::new();
    let mut offset = 0u64;
    let mut paused = progress.watch();
    progress.update("正在下载", offset, total, true);
    'request: loop {
        progress.resume().await;
        let mut request = client
            .get(url.clone())
            .bearer_auth(key)
            .header(header::ACCEPT_ENCODING, "identity");
        if offset > 0 {
            request = request
                .header(header::RANGE, format!("bytes={offset}-"))
                .header(header::IF_RANGE, &etag);
        }
        let mut reply = match tokio::time::timeout(Duration::from_secs(45), request.send()).await {
            Ok(Ok(response)) => response,
            _ => {
                progress.retry(interrupted()).await?;
                continue;
            }
        };
        if transient(reply.status()) {
            progress.retry(error(reply.status())).await?;
            continue;
        }
        if !reply.status().is_success() {
            return Err(error(reply.status()));
        }
        let headers = reply.headers();
        if headers.get_all(header::ETAG).iter().count() > 1
            || headers.get_all(header::CONTENT_RANGE).iter().count() > 1
        {
            return Err(invalid());
        }
        let validator = headers.get(header::ETAG);
        if validator.is_some_and(|v| v.as_bytes() != etag.as_bytes())
            || headers
                .get(header::CONTENT_TYPE)
                .is_none_or(|v| v.as_bytes() != SCENE_MIME.as_bytes())
            || headers
                .get(header::CONTENT_ENCODING)
                .is_some_and(|v| v != "identity")
        {
            return Err(invalid());
        }
        match reply.status() {
            StatusCode::PARTIAL_CONTENT if offset > 0 => {
                let expected = format!("bytes {offset}-{}/{total}", total - 1);
                if validator.is_none()
                    || headers
                        .get(header::CONTENT_RANGE)
                        .is_none_or(|v| v.as_bytes() != expected.as_bytes())
                {
                    return Err(invalid());
                }
            }
            StatusCode::OK if !headers.contains_key(header::CONTENT_RANGE) => {
                // Older services and proxies may ignore the range completely.
                // A 200 is always a replacement, never a suffix to append.
                if offset > 0 {
                    file.set_len(0).await.map_err(|_| disk())?;
                    file.rewind().await.map_err(|_| disk())?;
                    hash = Sha256::new();
                    offset = 0;
                }
            }
            _ => return Err(invalid()),
        }
        if reply.content_length().is_some_and(|n| n != total - offset) {
            return Err(invalid());
        }
        progress.update("已下载", offset, total, true);
        while offset < total {
            let read = tokio::select! {
                biased;
                _=paused.wait_for(|p|*p)=>continue 'request,
                result=tokio::time::timeout(Duration::from_secs(45),reply.chunk())=>result,
            };
            let data = match read {
                Ok(Ok(Some(bytes))) => bytes,
                _ => {
                    progress.retry(interrupted()).await?;
                    continue 'request;
                }
            };
            if data.len() as u64 > total - offset {
                return Err(invalid());
            }
            file.write_all(&data).await.map_err(|_| disk())?;
            hash.update(&data);
            offset += data.len() as u64;
            progress.update("已下载", offset, total, true);
        }
        if !matches!(
            tokio::time::timeout(Duration::from_secs(45), reply.chunk()).await,
            Ok(Ok(None))
        ) {
            return Err(invalid());
        }
        break;
    }
    progress.update("核对完整文件", total, total, false);
    file.flush().await.map_err(|_| disk())?;
    file.sync_all().await.map_err(|_| disk())?;
    drop(file);
    if format!("{:x}", hash.finalize()) != item.digest {
        return Err(invalid());
    }
    Ok(temp)
}
