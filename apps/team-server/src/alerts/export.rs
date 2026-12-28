//! Export alert facts for one show, without user labels, raw destinations
//! or draft contents. The spool releases the member lock before transfer.
use super::DB;
use crate::store::Api;
use axum::{
    Json,
    extract::State,
    http::{HeaderMap, StatusCode, header},
};

#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Export {
    show: i64,
}

pub(crate) async fn download(
    State(pool): State<deadpool_postgres::Pool>,
    headers: HeaderMap,
    Json(export): Json<Export>,
) -> axum::response::Response {
    let result: Api<_> = async {
        let token = headers
            .get(header::AUTHORIZATION)
            .and_then(|h| h.to_str().ok())
            .and_then(|s| s.strip_prefix("Bearer "))
            .ok_or(StatusCode::UNAUTHORIZED)?;
        let mut db = pool.get().await.map_err(|_| DB)?;
        let tx = db.transaction().await.map_err(|_| DB)?;
        let (team, _, _) = crate::store::authorize(&tx, token, false).await?;
        let show = export.show;
        if tx
            .query_opt(
                "SELECT 1 FROM os_schedules WHERE team=$1 AND id=$2",
                &[&team, &show],
            )
            .await
            .map_err(|_| DB)?
            .is_none()
        {
            return Err(StatusCode::NOT_FOUND);
        }
        let copy = format!(include_str!("export.sql"), team = team, show = show);
        crate::billing::spool(tx, &copy).await
    }
    .await;
    crate::billing::csv_response(result)
}
