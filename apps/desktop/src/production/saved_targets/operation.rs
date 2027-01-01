//! Keep interactive system prompts off the render thread. Results go
//! only to the requesting window and never start or update a broadcast.
use super::*;
use std::sync::mpsc;
const BUSY: &str = "无法完成本次存储操作，请重新尝试。";

pub(super) enum Request {
    Review(Action),
    Confirm(Pending),
}

pub(super) enum Reply {
    Review(Pending),
    Loaded(Vec<Destination>),
    Done(&'static str),
}

impl Request {
    fn run(self, room: &Room, draft: Vec<Destination>, external: bool) -> Result<Reply> {
        let pending = match self {
            Self::Review(action) => {
                if matches!(action, Action::Save) {
                    if draft.is_empty() {
                        return Err("请先添加推流目标");
                    }
                    checked_outputs(&draft, false)?;
                }
                let previous = room.store.snapshot()?;
                let choices = match (&action, &previous) {
                    (Action::Load, Some(saved)) => {
                        room.decode(saved)?.into_iter().map(|d| (true, d)).collect()
                    }
                    (Action::Save, _) | (Action::Delete, Some(_)) => vec![],
                    _ => return Err("本房间没有已保存的推流目标"),
                };
                return Ok(Reply::Review(Pending {
                    action,
                    external,
                    draft,
                    previous,
                    choices,
                }));
            }
            Self::Confirm(p) => p,
        };
        if pending.draft != draft || pending.external != external {
            return Err(CHANGED);
        }
        let previous = pending.previous.as_ref();
        match pending.action {
            Action::Save => {
                room.save(draft, previous)?;
                Ok(Reply::Done(if room.store.background() {
                    "已存入本机钥匙串。下次请点「读取已存目标」。"
                } else {
                    "已为当前 Windows 用户加密保存。下次请点「读取已存目标」。"
                }))
            }
            Action::Load => {
                if room.store.snapshot()?.as_ref() != previous || previous.is_none() {
                    return Err(CHANGED);
                }
                let selected: Vec<_> = pending
                    .choices
                    .into_iter()
                    .filter_map(|(on, d)| on.then_some(d))
                    .collect();
                if selected.is_empty() {
                    return Err("请至少选择一个目标");
                }
                checked_outputs(&selected, external)?;
                Ok(Reply::Loaded(selected))
            }
            Action::Delete => {
                room.store.delete(previous.ok_or(CHANGED)?)?;
                Ok(Reply::Done(
                    "已删除本地保存的目标。窗口里已填写的目标仍可使用。",
                ))
            }
        }
    }
}

pub(super) struct Running {
    draft: Vec<Destination>,
    external: bool,
    pub(super) writing: bool,
    rx: mpsc::Receiver<Result<Reply>>,
}

impl Local {
    pub(super) fn submit(
        &mut self,
        ctx: &egui::Context,
        request: Request,
        draft: &[Destination],
        external: bool,
    ) -> Result<()> {
        if self.running.is_some() {
            return Err(BUSY);
        }
        let room = self.room.clone().ok_or(INVALID)?;
        let writing = matches!(
            &request,
            Request::Confirm(Pending {
                action: Action::Delete | Action::Save,
                ..
            })
        );
        let (tx, rx) = mpsc::channel();
        let targets = draft.to_vec();
        let background = room.store.background();
        let run = move || {
            let _ = tx.send(request.run(&room, targets, external));
        };
        if background {
            let ctx = ctx.clone();
            std::thread::Builder::new()
                .name("publish-targets".into())
                .spawn(move || {
                    run();
                    ctx.request_repaint();
                })
                .map_err(|_| BUSY)?;
        } else {
            run();
        }
        self.running = Some(Running {
            draft: draft.to_vec(),
            external,
            writing,
            rx,
        });
        Ok(())
    }

    pub(super) fn poll(
        &mut self,
        draft: &mut Vec<Destination>,
        external: bool,
        revision: &mut u64,
    ) -> Result<Option<&'static str>> {
        let Some(running) = &self.running else {
            return Ok(None);
        };
        if !running.writing && (running.external != external || running.draft != *draft) {
            self.cancel();
            return Err("目标或节目源已更改，已取消操作。");
        }
        let result = match running.rx.try_recv() {
            Ok(r) => r,
            Err(mpsc::TryRecvError::Empty) => return Ok(None),
            Err(mpsc::TryRecvError::Disconnected) => Err(BUSY),
        };
        self.running = None;
        match result? {
            Reply::Review(p) => {
                self.pending = Some(p);
                Ok(None)
            }
            Reply::Done(note) => Ok(Some(note)),
            Reply::Loaded(targets) => {
                *draft = targets;
                *revision += 1;
                Ok(Some(
                    "已载入所选目标。请核对平台、地址、推流码有效期和声音，重新检查本场设置。",
                ))
            }
        }
    }
}
