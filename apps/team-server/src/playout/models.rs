//! Optional, local-only model checks. The route operator selects the exact
//! tags to report. A calendar request cannot start a probe or choose its URL.
use deadpool_postgres::Pool;
use serde::Deserialize;
use std::time::Duration;
use tokio::sync::watch;
use tokio::time::timeout;

const TAGS: &str = "http://127.0.0.1:11434/api/tags";
const MAX_RESPONSE: usize = 512 * 1024;

pub(super) fn valid(names: &[String]) -> bool {
    names.len() <= 32
        && names.iter().enumerate().all(|(i, name)| {
            orange_program::team::preflight::valid_model(name) && !names[..i].contains(name)
        })
}

#[derive(Deserialize)]
struct Tag {
    name: String,
    remote_model: Option<String>,
    remote_host: Option<String>,
}
#[derive(Deserialize)]
struct Tags {
    models: Vec<Tag>,
}

fn filter(body: &[u8], names: &[String]) -> Option<Vec<String>> {
    let response = serde_json::from_slice::<Tags>(body).ok()?;
    Some(
        names
            .iter()
            .filter(|name| {
                response.models.iter().any(|tag| {
                    tag.name == **name
                        && tag.remote_model.as_deref().unwrap_or("").is_empty()
                        && tag.remote_host.as_deref().unwrap_or("").is_empty()
                })
            })
            .cloned()
            .collect(),
    )
}

async fn discover(client: &reqwest::Client, url: &str, names: &[String]) -> Option<Vec<String>> {
    let mut response = client.get(url).send().await.ok()?;
    if !response.status().is_success()
        || response
            .content_length()
            .is_some_and(|n| n > MAX_RESPONSE as u64)
    {
        return None;
    }
    let mut bytes = Vec::new();
    while let Some(chunk) = response.chunk().await.ok()? {
        if bytes.len() + chunk.len() > MAX_RESPONSE {
            return None;
        }
        bytes.extend_from_slice(&chunk);
    }
    filter(&bytes, names)
}

async fn save(
    pool: &Pool,
    route: i64,
    node: i64,
    runner: &str,
    names: &[String],
    found: Option<Vec<String>>,
) -> Option<()> {
    let db = pool.get().await.ok()?;
    db.execute("INSERT INTO os_node_model_checks(route,node,runner,checked_at,requested,installed)
        VALUES($1,$2,$3,floor(extract(epoch FROM clock_timestamp()))::bigint,$4,$5)
        ON CONFLICT(route,node,runner) DO UPDATE SET checked_at=EXCLUDED.checked_at,requested=EXCLUDED.requested,installed=EXCLUDED.installed",
        &[&route,&node,&runner,&names,&found]).await.ok()?;
    Some(())
}

fn client() -> Option<reqwest::Client> {
    reqwest::Client::builder()
        .no_proxy()
        .redirect(reqwest::redirect::Policy::none())
        .timeout(Duration::from_secs(2))
        .build()
        .ok()
}

pub(super) async fn monitor(
    pool: Pool,
    route: i64,
    node: i64,
    runner: String,
    names: Vec<String>,
    mut stop: watch::Receiver<bool>,
) {
    let Some(client) = client() else { return };
    loop {
        if *stop.borrow() {
            return;
        }
        let check = async {
            let found = discover(&client, TAGS, &names).await;
            // Keep reporting independent of lease renewal, even if the model
            // service or the database stops answering.
            let _ = timeout(
                Duration::from_secs(3),
                save(&pool, route, node, &runner, &names, found),
            )
            .await;
        };
        tokio::select! {_=stop.changed()=>return,_=check=>{}}
        tokio::select! {_=stop.changed()=>return,_=tokio::time::sleep(Duration::from_secs(30))=>{}}
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn require_a_bounded_explicit_list_of_distinct_local_tags() {
        assert!(valid(&[]));
        assert!(valid(&["cat:latest".into(), "demo:7b".into()]));
        for bad in [
            vec!["same".into(); 2],
            vec!["remote:cloud".into()],
            vec!["".into()],
            (0..33).map(|i| i.to_string()).collect(),
        ] {
            assert!(!valid(&bad));
        }
    }
    #[tokio::test]
    async fn a_local_inventory_can_only_report_the_requested_non_remote_subset() {
        use axum::{Router, response::Redirect, routing::get};
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap());
        let app=Router::new().route("/tags",get(||async{axum::Json(serde_json::json!({"models":[
            {"name":"cat:latest"},{"name":"unlisted-private"},{"name":"dog:3b","remote_model":"elsewhere"},
            {"name":"fish:7b","remote_host":"elsewhere"}
        ]}))})).route("/large",get(||async{" ".repeat(MAX_RESPONSE+1)}))
            .route("/redirect",get(||async{Redirect::temporary("/tags")}));
        let serve = tokio::spawn(async move {
            axum::serve(listener, app).await.unwrap();
        });
        let requested = ["cat:latest", "dog:3b", "fish:7b"].map(str::to_owned);
        let client = client().unwrap();
        assert_eq!(
            discover(&client, &format!("{url}/tags"), &requested)
                .await
                .unwrap(),
            ["cat:latest"]
        );
        for path in ["large", "redirect", "missing"] {
            assert!(
                discover(&client, &format!("{url}/{path}"), &requested)
                    .await
                    .is_none()
            );
        }
        assert!(filter(b"{}", &requested).is_none());
        serve.abort();
    }
}
