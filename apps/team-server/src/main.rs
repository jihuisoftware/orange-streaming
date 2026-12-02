mod billing;
mod control;
mod playout;
mod schedule;
mod store;
use axum::{
    Json, Router,
    extract::{DefaultBodyLimit, State},
    http::{HeaderMap, StatusCode, header},
    response::IntoResponse,
    routing::post,
};
use deadpool_postgres::Pool;
use orange_program::team::Action;
use std::{error::Error, io::Write, net::SocketAddr, time::Duration};
use tokio::net::TcpListener;

async fn api(
    State(pool): State<Pool>,
    headers: HeaderMap,
    Json(op): Json<Action>,
) -> impl IntoResponse {
    let result = async {
        let token = headers
            .get(header::AUTHORIZATION)
            .and_then(|h| h.to_str().ok())
            .and_then(|h| h.strip_prefix("Bearer "))
            .ok_or(StatusCode::UNAUTHORIZED)?;
        tokio::time::timeout(Duration::from_secs(15), store::execute(&pool, token, op))
            .await
            .map_err(|_| StatusCode::SERVICE_UNAVAILABLE)?
    }
    .await;
    let response = match result {
        Ok(reply) => Json(reply).into_response(),
        Err(status) => status.into_response(),
    };
    ([(header::CACHE_CONTROL, "no-store")], response)
}
#[tokio::main]
async fn main() -> Result<(), Box<dyn Error + Send + Sync>> {
    let args: Vec<_> = std::env::args().skip(1).collect();
    let url = std::env::var("ORANGE_DATABASE_URL")
        .map_err(|_| "set ORANGE_DATABASE_URL to a dedicated PostgreSQL database")?;
    let pool = store::open(&url).await?;
    match args.as_slice() {
        [op, profile] if op == "playout" => playout::run(&pool, profile).await?,
        [op, team, admin] if op == "create-team" => {
            let issued = store::create_team(&pool, team, admin).await?;
            println!("{}", serde_json::to_string(&issued)?);
        }
        [op] if op == "serve" => {
            let address: SocketAddr = std::env::var("ORANGE_TEAM_LISTEN")
                .unwrap_or_else(|_| "127.0.0.1:7843".into())
                .parse()?;
            if !address.ip().is_loopback() {
                return Err(
                    "bind to loopback and use an HTTPS reverse proxy for remote clients".into(),
                );
            }
            let listener = TcpListener::bind(address).await?;
            println!(
                "{}",
                serde_json::json!({"listening":listener.local_addr()?.to_string()})
            );
            std::io::stdout().flush()?;
            let app = Router::new()
                .route("/v1/team/usage.csv", post(billing::download))
                .route("/v1/team", post(api))
                .layer(DefaultBodyLimit::max(512 * 1024))
                .with_state(pool);
            axum::serve(listener, app)
                .with_graceful_shutdown(async {
                    let _ = tokio::signal::ctrl_c().await;
                })
                .await?;
        }
        _ => {
            return Err(
                "usage: orange-team-server create-team TEAM ADMIN | serve | playout PROFILE.json"
                    .into(),
            );
        }
    }
    Ok(())
}
