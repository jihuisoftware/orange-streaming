//! Opt-in loopback fixture. Bind exclusively and fail if a local model server
//! is running. No other process is stopped and no input is logged.
use axum::{Json, Router, http::StatusCode, routing::post};
use serde_json::{Value, json};
use std::{
    sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    },
    time::{Duration, Instant},
};

pub(crate) const MODEL: &str = "orange-fixture-only";

pub(crate) struct Server {
    _runtime: tokio::runtime::Runtime,
    requests: Arc<AtomicUsize>,
}
impl Server {
    pub fn start(slow: bool) -> Self {
        Self::listen(slow, false)
    }
    pub(crate) fn guided() -> Self {
        Self::listen(false, true)
    }
    fn listen(slow: bool, guided: bool) -> Self {
        assert_eq!(
            std::env::var("ORANGE_TEST_LOCAL_DRAFT_FIXTURE").as_deref(),
            Ok("1")
        );
        let runtime = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(1)
            .enable_all()
            .build()
            .unwrap();
        let requests = Arc::new(AtomicUsize::new(0));
        let count = requests.clone();
        runtime.block_on(async move {
            let listener=tokio::net::TcpListener::bind("127.0.0.1:11434").await.expect("reserve the unused local model port");
            let app=Router::new()
                .route("/api/show",post(|Json(v):Json<Value>|async move{
                    let status=if v["model"]==MODEL {StatusCode::OK} else {StatusCode::NOT_FOUND};
                    (status, Json(json!({})))
                }))
                .route("/api/chat",post(move |Json(body):Json<Value>|{
                    let requests=count.clone();
                    async move {
                        if body["model"]!=MODEL {return (StatusCode::NOT_FOUND, Json(json!({})));}
                        requests.fetch_add(1,Ordering::Release);
                        if guided {
                            let messages=body["messages"].as_array().unwrap();
                            let data=body["messages"].to_string();
                            let isolated=messages.iter().filter(|m|m["role"]=="user").count()==1
                                && !messages.iter().any(|m|m["role"]=="assistant")
                                && messages.last().unwrap()["content"]=="这个多少钱？"
                                && body["stream"]==false
                                && ["试播杯","试播杯售价 39 元","自提服务"].iter().all(|s|data.contains(s))
                                && ["private-","未审草稿","错误商品","青色外套","三十九元","CUP-17","SHIP-24"].iter().all(|s|!data.contains(s));
                            if !isolated{return (StatusCode::BAD_REQUEST,Json(json!({})));}
                            (StatusCode::OK,Json(json!({"done":true,"message":{"role":"assistant","content":"待审核样稿，试播杯售价 39 元。"}})))
                        } else if slow {
                            tokio::time::sleep(Duration::from_secs(8)).await;
                            (StatusCode::OK,Json(json!({"done":true,"message":{"role":"assistant","content":"late-fixture-answer"}})))
                        } else {
                            (StatusCode::INTERNAL_SERVER_ERROR,Json(json!({"error":"private-fixture-error"})))
                        }
                    }
                }));
            tokio::spawn(async move{axum::serve(listener,app).await.unwrap();});
        });
        Self {
            _runtime: runtime,
            requests,
        }
    }
    pub fn wait(&self) {
        let until = Instant::now() + Duration::from_secs(5);
        while self.requests.load(Ordering::Acquire) == 0 {
            assert!(
                Instant::now() < until,
                "fixture received no local model request"
            );
            std::thread::sleep(Duration::from_millis(10));
        }
        assert_eq!(self.requests.load(Ordering::Acquire), 1);
    }
}
