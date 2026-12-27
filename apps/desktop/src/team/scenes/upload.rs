use super::{
    Done, Failure, Package, SCENE_MIME, StatusCode, address,
    transfer::{Progress, Ticket, invalid, transient},
};
use orange_program::team::SCENE_PART;
use std::{io::SeekFrom, sync::Arc, time::Duration};
use tokio::io::{AsyncReadExt, AsyncSeekExt};

pub(super) async fn publish(
    base: String,
    key: String,
    package: Package,
    progress: Arc<Progress>,
) -> Result<Done, Failure> {
    let url = address(&base, &package.meta.digest)?;
    let total = package.meta.bytes as u64;
    let ticket = Ticket::create(&url, &key, total, &progress)?;
    let disk = || Failure::message("无法读取校验后的场景副本");
    let mut file = tokio::fs::File::from_std(package.file.reopen().map_err(|_| disk())?);
    let mut offset = 0;
    let mut attempted = 0;
    let mut probing = true;
    let mut supported = false;
    progress.update("正在核对上传位置", 0, total, true);
    loop {
        let paused = *progress.watch().borrow();
        if paused {
            progress.resume().await;
            probing = true;
        }
        let committing = !probing && offset == total;
        let request = if probing {
            ticket.request("open")
        } else if committing {
            progress.update("正在验证和发布", offset, total, false);
            ticket.request("finish").timeout(Duration::from_secs(1800))
        } else {
            let n = (total - offset).min(SCENE_PART as u64);
            let mut bytes = vec![0; n as usize];
            file.seek(SeekFrom::Start(offset))
                .await
                .map_err(|_| disk())?;
            file.read_exact(&mut bytes).await.map_err(|_| disk())?;
            attempted = offset + n;
            ticket
                .request("part")
                .header("content-type", SCENE_MIME)
                .header(
                    "content-range",
                    format!("bytes {offset}-{}/{total}", attempted - 1),
                )
                .body(bytes)
        };
        let receipt = match ticket.send(request).await {
            Ok(value) => value,
            Err(e)
                if !supported
                    && matches!(
                        e.status,
                        Some(
                            StatusCode::NOT_FOUND
                                | StatusCode::METHOD_NOT_ALLOWED
                                | StatusCode::NOT_IMPLEMENTED
                        )
                    ) =>
            {
                progress.finish(false).await;
                progress.update("旧版服务，正在整包上传", 0, total, false);
                return super::legacy_publish(base, key, package).await;
            }
            Err(e)
                if e.status
                    .is_none_or(|s| transient(s) || s == StatusCode::CONFLICT) =>
            {
                progress.retry(e).await?;
                probing = true;
                continue;
            }
            Err(e) => return Err(e),
        };
        supported = true;
        if let Some(meta) = receipt.published {
            if !probing && !committing || receipt.offset != total || meta != package.meta {
                return Err(invalid());
            }
            progress.update("发布完成", total, total, false);
            return Ok(Done::Published(meta));
        }
        if committing
            || (!probing && receipt.offset != attempted)
            || (probing && ![0, offset, attempted].contains(&receipt.offset))
        {
            return Err(invalid());
        }
        offset = receipt.offset;
        attempted = offset;
        probing = false;
        progress.update("已接收", offset, total, true);
    }
}
