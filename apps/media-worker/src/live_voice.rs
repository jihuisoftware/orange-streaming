use crate::{encode::FRAME_SAMPLES, monitor};
use orange_dialogue::{Dialogue, Exchange, Reply};
use serde_json::json;
use std::collections::VecDeque;
use std::io;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::sync::watch;

#[derive(Clone, PartialEq, Eq)]
pub enum Prompt {
    Say(String),
    Ask { model: String, question: String },
}
impl Prompt {
    fn valid(&self) -> bool {
        match self {
            Self::Say(text) => !text.trim().is_empty() && text.chars().count() <= 2000,
            Self::Ask { model, question } => {
                !model.trim().is_empty()
                    && model.len() <= 256
                    && !question.trim().is_empty()
                    && question.chars().count() <= 800
            }
        }
    }
}
struct Prepared {
    generation: u64,
    pcm: Vec<i16>,
    exchange: Option<Exchange>,
}
type Ready = Arc<Mutex<Option<Prepared>>>;
type History = Arc<Mutex<Vec<Exchange>>>;

pub struct Voice {
    generation: Arc<AtomicU64>,
    jobs: watch::Sender<Option<(u64, Prompt)>>,
    ready: Ready,
    history: History,
    accepted: Mutex<VecDeque<(String, u64, Prompt)>>,
}
impl Voice {
    pub fn start(character: String) -> io::Result<Self> {
        let generation = Arc::new(AtomicU64::new(0));
        let active = Arc::clone(&generation);
        let ready: Ready = Default::default();
        let completed = Arc::clone(&ready);
        let history: History = Default::default();
        let context = Arc::clone(&history);
        let (jobs, mut changes) = watch::channel::<Option<(u64, Prompt)>>(None);
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()?;
        let mut dialogue = Dialogue::open()?;
        std::thread::spawn(move || {
            while rt.block_on(changes.changed()).is_ok() {
                let Some((id, prompt)) = changes.borrow_and_update().clone() else {
                    continue;
                };
                let cancelled = || active.load(Ordering::Acquire) != id;
                if cancelled() {
                    continue;
                }
                match prepare(id, prompt, &character, &context, &mut dialogue, &cancelled) {
                    Ok(Some(item)) if !cancelled() => {
                        *completed.lock().expect("voice result") = Some(item);
                    }
                    Err(error) if !cancelled() => {
                        monitor::report(
                            json!({"cue":{"generation":id,"state":"failed","error":error}}),
                        );
                    }
                    _ => {}
                }
            }
        });
        Ok(Self {
            generation,
            jobs,
            ready,
            history,
            accepted: Mutex::new(VecDeque::new()),
        })
    }
    pub fn submit(&self, key: String, prompt: Prompt, opening: bool) -> Result<u64, &'static str> {
        if key.is_empty() || key.len() > 96 || !prompt.valid() {
            return Err("invalid cue");
        }
        let mut accepted = self.accepted.lock().expect("cue command");
        if let Some((_, id, old)) = accepted.iter().find(|(k, _, _)| k == &key) {
            return if old == &prompt {
                Ok(*id)
            } else {
                Err("cue ID reused with different content")
            };
        }
        if opening && self.generation.load(Ordering::Acquire) != 0 {
            return Ok(0);
        }
        let id = self.generation.fetch_add(1, Ordering::AcqRel) + 1;
        if accepted.len() >= 128 {
            accepted.pop_front();
        }
        accepted.push_back((key, id, prompt.clone()));
        let state = match &prompt {
            Prompt::Ask { .. } => "thinking",
            Prompt::Say(_) => "synthesizing",
        };
        monitor::report(json!({"cue":{"generation":id,"state":state}}));
        self.jobs.send_replace(Some((id, prompt)));
        Ok(id)
    }
    pub fn cancel(&self) {
        let _guard = self.accepted.lock().expect("cue command");
        let id = self.generation.fetch_add(1, Ordering::AcqRel) + 1;
        self.jobs.send_replace(None);
        monitor::report(json!({"cue":{"generation":id,"state":"cancelled"}}));
    }
}

fn prepare(
    id: u64,
    prompt: Prompt,
    character: &str,
    context: &History,
    dialogue: &mut Dialogue,
    cancelled: &impl Fn() -> bool,
) -> Result<Option<Prepared>, String> {
    let (text, exchange) = match prompt {
        Prompt::Say(text) => (text, None),
        Prompt::Ask { model, question } => {
            dialogue.ask(
                &model,
                character,
                &context.lock().expect("conversation"),
                &question,
            );
            let answer = loop {
                if cancelled() {
                    dialogue.cancel();
                    return Ok(None);
                }
                match dialogue.poll() {
                    Some(Reply::Answer(answer)) => break answer,
                    Some(Reply::Error(e)) => return Err(e),
                    Some(Reply::Models(_)) => return Err("unexpected model list".into()),
                    None => std::thread::sleep(Duration::from_millis(15)),
                }
            };
            if answer.chars().count() > 2000 {
                return Err("回答超出单次播报长度".into());
            }
            (answer.clone(), Some(Exchange { question, answer }))
        }
    };
    if cancelled() {
        return Ok(None);
    }
    monitor::report(json!({"cue":{"generation":id,"state":"synthesizing","utterance":text}}));
    Ok(orange_voice::programme_pcm(&text, cancelled)
        .map_err(|e| e.to_string())?
        .map(|pcm| Prepared {
            generation: id,
            pcm,
            exchange,
        }))
}

#[derive(Default)]
pub struct Track {
    current: Option<Prepared>,
    cursor: usize,
    mouth: f32,
    finished: bool,
}
impl Track {
    pub fn block(&mut self, voice: &Voice, sample: u64) -> ([i16; FRAME_SAMPLES], u8) {
        let id = voice.generation.load(Ordering::Acquire);
        if self
            .current
            .as_ref()
            .is_some_and(|item| item.generation != id)
        {
            *self = Self::default();
        }
        if let Some(item) = voice.ready.lock().expect("voice result").take()
            && item.generation == id
        {
            monitor::report(
                json!({"cue":{"generation":id,"state":"speaking","samples":item.pcm.len(),"start_sample_48k":sample}}),
            );
            *self = Self {
                current: Some(item),
                ..Default::default()
            };
        }
        let mut block = [0; FRAME_SAMPLES];
        let Some(item) = &self.current else {
            return (block, 0);
        };
        let count = (item.pcm.len() - self.cursor).min(FRAME_SAMPLES);
        block[..count].copy_from_slice(&item.pcm[self.cursor..self.cursor + count]);
        self.cursor += count;
        let rms = (block
            .iter()
            .map(|&v| (f32::from(v) / 32768.).powi(2))
            .sum::<f32>()
            / FRAME_SAMPLES as f32)
            .sqrt();
        self.mouth = self.mouth * 0.25 + 0.75 * ((rms - 0.006) * 650.).clamp(0., 100.);
        self.finished = self.cursor == item.pcm.len();
        (block, self.mouth.round() as u8)
    }

    pub fn encoded(&mut self, voice: &Voice, audible: bool) {
        if let Some(item) = &mut self.current
            && !audible
        {
            item.exchange = None;
        }
        if !self.finished {
            return;
        }
        if let Some(item) = self.current.take()
            && voice.generation.load(Ordering::Acquire) == item.generation
        {
            if let Some(exchange) = item.exchange {
                let mut history = voice.history.lock().expect("conversation");
                if history.len() >= 6 {
                    history.remove(0);
                }
                history.push(exchange);
            }
            monitor::report(json!({"cue":{"generation":item.generation,"state":"finished"}}));
        }
        *self = Self::default();
    }
}
