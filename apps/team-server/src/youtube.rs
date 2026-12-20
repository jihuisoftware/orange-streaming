use crate::audience::{self, Error, Poll, Source};
use deadpool_postgres::Pool;
use orange_youtube::{Google, Keys};
use std::time::Duration;
mod oauth;
#[cfg(test)]
mod tests;
pub use oauth::authorize;
pub async fn run(pool: &Pool, team: i64, show: i64, video: &str) -> Result<(), Error> {
    let mut google = Google::new(Keys::env()?)?;
    collect(
        pool,
        &Source {
            team,
            show,
            video: video.into(),
        },
        &mut google,
    )
    .await
}
async fn collect(pool: &Pool, s: &Source, google: &mut Google) -> Result<(), Error> {
    audience::bind(pool, s).await?;
    loop {
        match audience::lease(pool, s).await {
            Ok(Poll::Done) => return Ok(()),
            Ok(Poll::Ready(l)) => {
                let result = google.page(&s.video, &l).await;
                if audience::commit(pool, s, &l, result).await.is_err() {
                    eprintln!("chat checkpoint unavailable");
                }
            }
            Ok(Poll::Wait) => {}
            Err(_) => {
                eprintln!("chat database unavailable");
                tokio::time::sleep(Duration::from_secs(3)).await;
            }
        }
        tokio::select! {_=tokio::signal::ctrl_c()=>return Ok(()),_=tokio::time::sleep(Duration::from_secs(1))=>{}}
    }
}
