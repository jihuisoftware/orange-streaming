//! A directory change is a confirmed split of the current run. Probe a
//! candidate off the UI thread and bind the result to the displayed part.
use eframe::egui;
use orange_program::recording::{
    MIB, Recording,
    split::{Relocate, Request, Status},
};
use serde_json::Value;
use std::{
    path::{Path, PathBuf},
    sync::mpsc,
    time::{Duration, Instant},
};

const TTL: Duration = Duration::from_secs(30);
#[derive(Clone, PartialEq, Eq)]
struct Scope {
    session: String,
    split: Request,
    source: Recording,
}
impl Scope {
    fn read(session: Option<&str>, r: &Value) -> Option<Self> {
        if r["relocation"]["version"] != 1
            || r["state"] != "recording"
            || !r["draining_run"].is_null()
        {
            return None;
        }
        let status: Status = serde_json::from_value(r["split"].clone()).ok()?;
        if status.busy() {
            return None;
        }
        let source = Recording {
            directory: Path::new(r["path"].as_str()?).parent()?.to_owned(),
            segment_seconds: r["relocation"]["segment_seconds"]
                .as_u64()?
                .try_into()
                .ok()?,
            reserve_mib: r["reserve_mib"].as_u64()?.try_into().ok()?,
            keep_recent: serde_json::from_value(r["keep_recent"].clone()).ok()?,
            clean: r["clean"].as_bool()?,
            canvas: serde_json::from_value(r["canvas"].clone()).ok()?,
            container: serde_json::from_value(r["container"].clone()).ok()?,
        };
        source.validate(source.canvas.is_some()).ok()?;
        Some(Self {
            session: session?.into(),
            split: Request {
                run: r["run"].as_u64()?,
                part: r["parts"].as_u64()?.try_into().ok()?,
                revision: status.revision,
                cancel: false,
                keep_recent: source.keep_recent,
            },
            source,
        })
    }
    // A periodic rollover can finish while the system folder picker is
    // open. Keep the probe only if the run, policy, split revision and
    // current directory still agree. Confirm against the latest part.
    fn follows(&self, old: &Self) -> bool {
        self.session == old.session
            && self.source == old.source
            && self.split.run == old.split.run
            && self.split.revision == old.split.revision
            && self.split.part >= old.split.part
    }

    fn probe(&self, directory: PathBuf) -> Result<Checked, &'static str> {
        let mut candidate = self.source.clone();
        candidate.directory = directory;
        candidate.validate(candidate.canvas.is_some())?;
        let canonical = |p: &Path| {
            p.canonicalize()
                .map_err(|_| "无法核对录像目录，请重新选择。")
        };
        if canonical(&candidate.directory)? == canonical(&self.source.directory)? {
            return Err("请选一个不同的录像目录。");
        }
        let free = orange_sessions::storage::check_directory(&candidate)?;
        Ok(Checked {
            directory: candidate.directory,
            free,
            at: Instant::now(),
        })
    }
}

struct Checked {
    directory: PathBuf,
    free: Option<u64>,
    at: Instant,
}
impl Checked {
    fn fresh(&self) -> bool {
        self.at.elapsed() < TTL
    }
}
type Outcome = Option<Result<Checked, &'static str>>;

#[derive(Default)]
pub(crate) struct Panel {
    scope: Option<Scope>,
    pending: Option<mpsc::Receiver<Outcome>>,
    checked: Outcome,
}
impl Panel {
    fn choose(&mut self, ctx: &egui::Context, scope: Scope) {
        let (tx, rx) = mpsc::channel();
        self.scope = Some(scope.clone());
        self.pending = Some(rx);
        self.checked = None;
        let ctx = ctx.clone();
        if std::thread::Builder::new()
            .name("recording-directory".into())
            .spawn(move || {
                let result = rfd::FileDialog::new()
                    .set_title("选择下一段录像的保存目录")
                    .pick_folder()
                    .map(|dir| scope.probe(dir));
                let _ = tx.send(result);
                ctx.request_repaint();
            })
            .is_err()
        {
            self.pending = None;
            self.checked = Some(Err("无法启动目录检查。"));
        }
    }

    #[cfg(test)]
    pub(crate) fn select(&mut self, session: Option<&str>, r: &Value, directory: PathBuf) {
        let scope = Scope::read(session, r).unwrap();
        self.checked = Some(scope.probe(directory));
        self.scope = Some(scope);
    }

    pub(crate) fn show(
        &mut self,
        ui: &mut egui::Ui,
        session: Option<&str>,
        r: &Value,
        enabled: bool,
    ) -> Option<Relocate> {
        let current = Scope::read(session, r);
        if let Some(old) = &self.scope {
            if current.as_ref().is_some_and(|now| now.follows(old)) {
                self.scope.clone_from(&current);
            } else {
                *self = Self::default();
            }
        }
        let scope = current?;
        let enabled = enabled && r["split"]["ready"] == true;
        if let Some(rx) = &self.pending {
            match rx.try_recv() {
                Ok(outcome) => self.checked = outcome,
                Err(mpsc::TryRecvError::Empty) => {
                    ui.horizontal(|ui| {
                        ui.spinner();
                        ui.label("正在选择并试写新目录，原录像继续。");
                    });
                    return None;
                }
                Err(_) => self.checked = Some(Err("目录检查已中断。")),
            }
            self.pending = None;
        }
        if ui
            .add_enabled(enabled, egui::Button::new("换目录续录…"))
            .on_hover_text("试写并确认后，从下一个关键帧开始在新目录分段。现有文件留在原处。")
            .clicked()
        {
            self.choose(ui.ctx(), scope);
            return None;
        }
        match self.checked.as_ref()? {
            Err(message) => {
                ui.colored_label(ui.visuals().warn_fg_color, *message);
                None
            }
            Ok(checked) => {
                let fresh = checked.fresh();
                let confirm=ui.push_id((&scope.session,scope.split.run,scope.split.part,scope.split.revision),|ui|{
                    ui.group(|ui| {
                        ui.strong(format!("核对续录目录 · 当前第 {} 段",scope.split.part));
                        ui.label(format!("当前 · {}",scope.source.directory.display()));
                        ui.label(format!("新目录 · {}",checked.directory.display()));
                        if let Some(bytes)=checked.free {
                            ui.weak(format!("试写时可用 {} MiB · 预留 {} MiB",bytes/MIB,scope.source.reserve_mib));
                        } else {
                            ui.weak("试写成功，无法读取可用空间。");
                        }
                        ui.weak("已有文件留在原处。后续分段和新保存的即时回放使用新目录。");
                        ui.weak("画幅、混音和格式保持不变。请先确认目标磁盘可用。");
                        if let Some(n)=scope.split.keep_recent {
                            ui.colored_label(ui.visuals().warn_fg_color,format!("新旧目录合计只保留最近 {n} 个完整分段。更早的未保护文件会被永久删除。"));
                        }
                        if !fresh {ui.weak("检查超过 30 秒，请重新选取并试写。");}
                        ui.horizontal_wrapped(|ui| {
                            if ui.add_enabled(enabled && fresh,egui::Button::new("确认换目录续录")).clicked(){
                                Some(true)
                            } else if ui.button("取消换目录").clicked(){
                                Some(false)
                            } else {
                                None
                            }
                        }).inner
                    }).inner
                }).inner?;
                let result = confirm.then(|| Relocate {
                    split: scope.split,
                    directory: checked.directory.clone(),
                });
                *self = Self::default();
                result
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn an_automatic_part_change_keeps_only_a_matching_directory_probe() {
        let base = tempfile::tempdir().unwrap();
        let other = tempfile::tempdir().unwrap();
        let mut r = json!({"run":6,"state":"recording","path":base.path().join("first.mp4"),
            "container":"mp4","clean":true,"canvas":"portrait","reserve_mib":32,
            "parts":1,"keep_recent":null,"relocation":{"version":1,"segment_seconds":60},
            "split":{"revision":2,"from_part":0,"phase":"idle","ready":true}});
        let scope = Scope::read(Some("show"), &r).unwrap();
        assert!(scope.probe(base.path().into()).is_err());
        assert!(scope.probe(base.path().join("missing")).is_err());
        let mut check = scope.probe(other.path().into()).unwrap();
        assert!(check.fresh());
        check.at -= TTL;
        assert!(!check.fresh());
        r["parts"] = 2.into();
        r["path"] = json!(base.path().join("two.mp4"));
        let next = Scope::read(Some("show"), &r).unwrap();
        assert!(next.follows(&scope) && !scope.follows(&next));
        assert!(!Scope::read(Some("another"), &r).unwrap().follows(&scope));
        for (path, value) in [
            ("/run", json!(7)),
            ("/split/revision", json!(3)),
            ("/clean", json!(false)),
            ("/path", json!(other.path().join("two.mp4"))),
            ("/state", json!("paused")),
            ("/reserve_mib", json!(128)),
            ("/relocation/version", json!(0)),
            ("/split/phase", json!("queued")),
            ("/draining_run", json!(3)),
        ] {
            let mut s = r.clone();
            s["draining_run"] = Value::Null;
            *s.pointer_mut(path).unwrap() = value;
            assert!(
                Scope::read(Some("show"), &s).is_none_or(|v| !v.follows(&scope)),
                "{path}"
            );
        }
    }
}
