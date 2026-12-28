mod alerts;
mod assets;
mod audience;
mod billing;
mod control;
mod nodes;
mod playout;
mod preview;
mod quality;
mod scenes;
mod schedule;
mod store;
mod viewing;
mod youtube;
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

// Returning a 403 while a client is still sending can cause an HTTP/1
// reset on Windows. Only drain small, known-length uploads from an already
// authenticated viewer, after releasing the database connection. Never
// unpack, persist or validate the denied contents.
async fn discard_viewer_upload(headers: &HeaderMap, body: axum::body::Body) {
    use futures_util::StreamExt;
    const LIMIT: usize = 2 * 1024 * 1024;
    if headers.contains_key(header::EXPECT)
        || !headers
            .get(header::CONTENT_LENGTH)
            .and_then(|v| v.to_str().ok())
            .and_then(|s| s.parse::<usize>().ok())
            .is_some_and(|n| n <= LIMIT)
    {
        return;
    }
    let _ = tokio::time::timeout(Duration::from_secs(2), async move {
        let mut bytes = body.into_data_stream();
        let mut left = LIMIT;
        while let Some(Ok(chunk)) = bytes.next().await {
            let Some(rest) = left.checked_sub(chunk.len()) else {
                break;
            };
            left = rest;
        }
    })
    .await;
}

// An upload can be rejected before the body has arrived. Do not let an
// HTTP/1 client reuse that socket for the next operation while the server
// is dropping the unread body. Keep HTTP/2 stream handling independent.
async fn rejected_upload(
    request: axum::extract::Request,
    next: axum::middleware::Next,
) -> axum::response::Response {
    let upload = request.method() == axum::http::Method::POST
        && matches!(
            request.version(),
            axum::http::Version::HTTP_10 | axum::http::Version::HTTP_11
        );
    let mut response = next.run(request).await;
    if upload && !response.status().is_success() {
        response.headers_mut().insert(
            header::CONNECTION,
            axum::http::HeaderValue::from_static("close"),
        );
    }
    response
}

fn graphics_requested(headers: &HeaderMap) -> bool {
    headers
        .get(orange_program::resources::GRAPHICS_HEADER)
        .is_some_and(|h| h == "1")
}

fn legacy_resources(reply: &mut orange_program::team::Reply) {
    use orange_program::team::Reply;
    match reply {
        Reply::CueQueued(c) | Reply::Console(c) => {
            if let Some(m) = c.resources.as_mut() {
                m.graphics = None;
            }
        }
        Reply::Runs { attempts, .. } => {
            for run in attempts {
                for m in &mut run.resources {
                    m.graphics = None;
                }
            }
        }
        _ => {}
    }
}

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
        Ok(mut reply) => {
            if headers
                .get(orange_program::team::answers::SILENCE_HEADER)
                .is_none_or(|v| v != "1")
                && let orange_program::team::Reply::AnswerHistory(page) = &mut reply
            {
                // Version 0.2.143 rejects unknown fields on archive entries.
                for entry in &mut page.entries {
                    entry.silence = None;
                }
            }
            if !graphics_requested(&headers) {
                legacy_resources(&mut reply);
            }
            Json(reply).into_response()
        }
        Err(status) => status.into_response(),
    };
    ([(header::CACHE_CONTROL, "no-store")], response)
}
#[tokio::main]
async fn main() -> Result<(), Box<dyn Error + Send + Sync>> {
    let args: Vec<_> = std::env::args().skip(1).collect();
    const USAGE: &str = "orange-team-server verify-alerts FILE.csv | verify-quality FILE.csv | verify-usage FILE.csv | create-team TEAM ADMIN | serve | playout PROFILE.json [--bind-scene DIGEST] | youtube-authorize NEW_FILE | youtube-chat TEAM SHOW VIDEO_ID";
    if args.is_empty() || matches!(args.as_slice(),[v] if v=="--help"||v=="-h") {
        println!("{USAGE}");
        return Ok(());
    }
    if let [op, path] = args.as_slice()
        && op == "youtube-authorize"
    {
        return youtube::authorize(std::path::Path::new(path)).await;
    }
    if let [op, path] = args.as_slice()
        && op == "verify-usage"
    {
        let report = orange_program::usage::audit::verify(std::fs::File::open(path)?)?;
        println!("{}", serde_json::to_string(&report)?);
        return Ok(());
    }
    if let [op, path] = args.as_slice()
        && op == "verify-alerts"
    {
        let audit = orange_program::team::alerts::review::scan(std::fs::File::open(path)?)?;
        println!("{}", serde_json::to_string(&audit.summary)?);
        return Ok(());
    }
    if let [op, path] = args.as_slice()
        && op == "verify-quality"
    {
        let report = orange_program::output_minutes::audit::verify(std::fs::File::open(path)?)?;
        println!("{}", serde_json::to_string(&report)?);
        return Ok(());
    }
    let url = std::env::var("ORANGE_DATABASE_URL")
        .map_err(|_| "set ORANGE_DATABASE_URL to a dedicated PostgreSQL database")?;
    let pool = store::open(&url).await?;
    match args.as_slice() {
        [op, team, show, video] if op == "youtube-chat" => {
            youtube::run(&pool, team.parse()?, show.parse()?, video).await?
        }
        [op, profile] if op == "playout" => playout::run(&pool, profile, None).await?,
        [op, profile, flag, digest] if op == "playout" && flag == "--bind-scene" => {
            playout::run(&pool, profile, Some(digest)).await?
        }
        [op, team, admin] if op == "create-team" => {
            let issued = store::create_team(&pool, team, admin).await?;
            println!("{}", serde_json::to_string(&issued)?);
        }
        [op] if op == "serve" => {
            let leases = pool.clone();
            tokio::spawn(async move {
                loop {
                    if playout::leases::sweep(&leases).await.is_err() {
                        eprintln!("publisher lease cleanup unavailable");
                    }
                    tokio::time::sleep(Duration::from_secs(2)).await;
                }
            });
            let monitor = pool.clone();
            tokio::spawn(async move {
                loop {
                    if alerts::sweep(&monitor).await.is_err() {
                        eprintln!("alert sampling unavailable");
                    }
                    tokio::time::sleep(Duration::from_secs(1)).await;
                }
            });
            let maintenance = pool.clone();
            tokio::spawn(async move {
                loop {
                    if audience::maintain(&maintenance).await.is_err() {
                        eprintln!("chat retention maintenance unavailable");
                    }
                    if preview::expire(&maintenance).await.is_err() {
                        eprintln!("preview cleanup unavailable");
                    }
                    tokio::time::sleep(Duration::from_secs(30)).await;
                }
            });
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
                .route(
                    "/v1/team/assets/{digest}",
                    post(assets::upload).get(assets::download),
                )
                .route(
                    "/v1/team/scenes/{digest}",
                    post(scenes::upload).get(scenes::download),
                )
                .route(
                    "/v1/team/scenes/{digest}/transfer",
                    post(scenes::transfer::handle)
                        .layer(axum::Extension(scenes::transfer::Registry::start())),
                )
                .route_layer(axum::middleware::from_fn(rejected_upload))
                .route("/v1/team/usage.csv", post(billing::download))
                .route("/v1/team/quality.csv", post(quality::download))
                .route("/v1/team/alerts.csv", post(alerts::export::download))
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
            return Err(USAGE.into());
        }
    }
    Ok(())
}
