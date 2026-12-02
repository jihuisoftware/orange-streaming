//! Local Ollama adapter. Requests are opt-in and only sent to the loopback server.
use reqwest::Client;
use serde::{Deserialize, Serialize};
use std::sync::mpsc;
use std::time::Duration;
use tokio::sync::watch;

const URL: &str = "http://127.0.0.1:11434";
const PERSONA: &str = "你是动物主播工作室的虚拟主持人。用自然简体中文回答观众，每次一到两句，适合直接朗读。记住本场对话中已说的信息。";

#[derive(Clone)]
pub struct Exchange {
    pub question: String,
    pub answer: String,
}

#[derive(Clone)]
enum Job {
    Discover,
    Ask {
        character: String,
        model: String,
        history: Vec<Exchange>,
        question: String,
    },
}

pub enum Reply {
    Models(Vec<String>),
    Answer(String),
    Error(String),
}

pub struct Dialogue {
    id: u64,
    job: watch::Sender<Option<(u64, Job)>>,
    responses: mpsc::Receiver<(u64, Reply)>,
}

impl Dialogue {
    pub fn open() -> std::io::Result<Self> {
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()?;
        let (job, mut request) = watch::channel::<Option<(u64, Job)>>(None);
        let (sender, responses) = mpsc::channel();
        let client = Client::builder()
            .no_proxy()
            .redirect(reqwest::redirect::Policy::none())
            .connect_timeout(Duration::from_secs(3))
            .timeout(Duration::from_secs(180))
            .build()
            .map_err(std::io::Error::other)?;
        std::thread::spawn(move || {
            rt.block_on(async move {
                loop {
                    let current = request.borrow_and_update().clone();
                    if let Some((id, job)) = current {
                        tokio::select! {
                            biased;
                            changed = request.changed() => {
                                if changed.is_err() { break; }
                                continue;
                            }
                            reply = run(&client, job) => {
                                let _ = sender.send((id, reply.unwrap_or_else(Reply::Error)));
                            }
                        }
                    }
                    if request.changed().await.is_err() {
                        break;
                    }
                }
            })
        });
        Ok(Self {
            id: 0,
            job,
            responses,
        })
    }

    fn submit(&mut self, job: Option<Job>) {
        self.id += 1;
        self.job.send_replace(job.map(|j| (self.id, j)));
    }

    pub fn discover(&mut self) {
        self.submit(Some(Job::Discover));
    }
    pub fn cancel(&mut self) {
        self.submit(None);
    }
    pub fn ask(&mut self, model: &str, character: &str, history: &[Exchange], question: &str) {
        let start = history.len().saturating_sub(6);
        self.submit(Some(Job::Ask {
            character: character.to_owned(),
            model: model.into(),
            history: history[start..].to_vec(),
            question: question.into(),
        }));
    }

    pub fn poll(&self) -> Option<Reply> {
        self.responses
            .try_iter()
            .find_map(|(id, r)| (id == self.id).then_some(r))
    }
}

#[derive(Deserialize)]
struct Model {
    name: String,
    #[serde(default)]
    remote_model: Option<String>,
}

#[derive(Deserialize)]
struct Models {
    models: Vec<Model>,
}

#[derive(Serialize, Deserialize)]
struct Message {
    role: String,
    content: String,
}

impl Message {
    fn new(role: &str, text: &str) -> Self {
        Self {
            role: role.into(),
            content: text.into(),
        }
    }
}

async fn body<T: serde::de::DeserializeOwned>(
    builder: reqwest::RequestBuilder,
) -> Result<T, String> {
    let mut response = builder.send().await.map_err(|e| {
        if e.is_connect() {
            "无法连接本机 Ollama，请启动本机服务后重试".into()
        } else {
            format!("本机模型请求失败：{e}")
        }
    })?;
    let status = response.status();
    if !status.is_success() {
        return Err(format!("本机模型服务返回 HTTP {status}"));
    }
    let mut bytes = Vec::new();
    while let Some(chunk) = response.chunk().await.map_err(|e| e.to_string())? {
        if bytes.len() + chunk.len() > 2 * 1024 * 1024 {
            return Err("模型服务响应过大".into());
        }
        bytes.extend_from_slice(&chunk);
    }
    serde_json::from_slice(&bytes).map_err(|e| format!("无法读取本机模型响应：{e}"))
}

async fn run(client: &Client, job: Job) -> Result<Reply, String> {
    match job {
        Job::Discover => {
            let tags: Models = body(client.get(format!("{URL}/api/tags"))).await?;
            let names: Vec<_> = tags
                .models
                .into_iter()
                .filter(|m| {
                    m.remote_model.as_deref().unwrap_or("").is_empty()
                        && !m.name.ends_with(":cloud")
                        && !m.name.ends_with("-cloud")
                })
                .map(|m| m.name)
                .collect();
            if names.is_empty() {
                return Err("本机没有可用的本地模型".into());
            }
            Ok(Reply::Models(names))
        }
        Job::Ask {
            character,
            model,
            history,
            question,
        } => {
            // A user-chosen alias may point to a remote model even without a cloud suffix.
            let info: serde_json::Value = body(
                client
                    .post(format!("{URL}/api/show"))
                    .json(&serde_json::json!({"model": model})),
            )
            .await?;
            if ["remote_model", "remote_host"]
                .iter()
                .any(|key| info[*key].as_str().is_some_and(|v| !v.is_empty()))
            {
                return Err("请选择存储在本机的模型".into());
            }
            let mut messages = vec![Message::new(
                "system",
                &format!("{PERSONA} 当前所选角色的显示名为 {character:?}。"),
            )];
            for exchange in history {
                messages.push(Message::new("user", &exchange.question));
                messages.push(Message::new("assistant", &exchange.answer));
            }
            messages.push(Message::new("user", &question));
            #[derive(Deserialize)]
            struct Answer {
                message: Message,
                done: bool,
            }
            let answer: Answer = body(client.post(format!("{URL}/api/chat")).json(
                &serde_json::json!({
                    "model":model,"messages":messages,"stream":false,"think":false,
                    "options":{"num_ctx":4096,"num_predict":128}
                }),
            ))
            .await?;
            let text = answer.message.content.trim();
            if !answer.done || answer.message.role != "assistant" || text.is_empty() {
                return Err("未收到完整的模型回复".into());
            }
            Ok(Reply::Answer(text.into()))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::speech::{Progress, Speech};
    use std::time::Instant;

    fn wait(chat: &Dialogue) -> Reply {
        let deadline = Instant::now() + Duration::from_secs(190);
        loop {
            if let Some(reply) = chat.poll() {
                if let Reply::Error(e) = reply {
                    panic!("local chat: {e}");
                }
                return reply;
            }
            assert!(Instant::now() < deadline, "local dialogue timed out");
            std::thread::sleep(Duration::from_millis(25));
        }
    }

    #[test]
    #[ignore = "requires a local Chinese-capable Ollama model, Windows Mandarin voice and audio device"]
    fn real_model_recalls_previous_spoken_turn() {
        let mut chat = Dialogue::open().unwrap();
        chat.discover();
        let Reply::Models(models) = wait(&chat) else {
            panic!("no models");
        };
        let model = std::env::var("ORANGE_TEST_LOCAL_MODEL").unwrap_or_else(|_| models[0].clone());
        assert!(models.contains(&model));
        let question = "请记住我今天的代号是蓝桃七号，只回答收到。";
        chat.ask(&model, "小橘", &[], question);
        let Reply::Answer(first) = wait(&chat) else {
            panic!("no first answer");
        };
        let voice = Speech::with_monitor_muted(true);
        voice.speak(&first).unwrap();
        let deadline = Instant::now() + Duration::from_secs(70);
        let mut articulated = false;
        'played: loop {
            for event in voice.updates() {
                match event {
                    Progress::Playing { mouth, .. } => articulated |= mouth > 5,
                    Progress::Finished => break 'played,
                    Progress::Failed(e) => panic!("spoken answer: {e}"),
                }
            }
            assert!(Instant::now() < deadline, "spoken reply did not finish");
            std::thread::sleep(Duration::from_millis(15));
        }
        assert!(articulated, "spoken reply did not drive the character");
        let history = [Exchange {
            question: question.into(),
            answer: first,
        }];
        chat.ask(
            &model,
            "小橘",
            &history,
            "我刚才告诉你的代号是什么？只说代号。",
        );
        let Reply::Answer(answer) = wait(&chat) else {
            panic!("no second answer");
        };
        assert!(
            answer.contains("蓝桃七号"),
            "unexpected follow-up: {answer}"
        );
        eprintln!("{model}: {}", answer);
    }
}
