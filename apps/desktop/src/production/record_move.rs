//! A directory change is a confirmed split of the current run. Probe a
//! candidate off the UI thread and bind the result to the displayed part.
use eframe::egui;
use orange_program::recording::{
    MIB, Recording,
    split::{Plan, Relocate, Request, Status, Trigger},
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
        let approved = canonical(&candidate.directory)?;
        if approved == canonical(&self.source.directory)? {
            return Err("请选一个不同的录像目录。");
        }
        let free = orange_sessions::storage::check_directory(&candidate)?;
        if canonical(&candidate.directory)? != approved {
            return Err("检测期间目录已变化，请重新选择。");
        }
        Ok(Checked {
            canonical: approved,
            directory: candidate.directory,
            free,
            at: Instant::now(),
        })
    }
}

struct Checked {
    canonical: PathBuf,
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

fn conditions(
    ui: &mut egui::Ui,
    choice: &mut Option<Trigger>,
    scope: &Scope,
    checked: &Checked,
    r: &Value,
) -> bool {
    if r["relocation"]["plans"] != true {
        *choice = None;
        return true;
    }
    ui.horizontal_wrapped(|ui| {
        if ui
            .selectable_label(choice.is_none(), "下个关键帧")
            .clicked()
        {
            *choice = None;
        }
        if ui
            .selectable_label(matches!(choice, Some(Trigger::After { .. })), "按已录时长")
            .clicked()
        {
            *choice = Some(Trigger::After { seconds: 60 });
        }
        if ui
            .selectable_label(
                matches!(choice, Some(Trigger::LowSpace { .. })),
                "按剩余空间",
            )
            .clicked()
        {
            *choice = Some(Trigger::LowSpace { headroom_mib: 1024 });
        }
        if r["relocation"]["storage_fault"] == true
            && ui
                .selectable_label(*choice == Some(Trigger::StorageFault), "写盘故障时")
                .clicked()
        {
            *choice = Some(Trigger::StorageFault);
        }
    });
    match choice {
        Some(Trigger::StorageFault) => {
            if r["relocation"]["storage_fault"] != true || checked.free.is_none() {
                ui.weak("备用目录需要新版媒体进程和可用空间读数，请重新检查。");
                return false;
            }
            ui.colored_label(ui.visuals().warn_fg_color,"建议选另一块磁盘。原盘写入失败或低于预留时，仅尝试一次。等待新关键帧期间录像会中断，原盘末段可能不完整。");
            ui.weak(
                "推流继续。即时回放缓存会关闭。磁盘长期卡住、写入队列溢出或编码故障不能触发续录。",
            );
        }
        None => return true,
        Some(Trigger::After { seconds }) => {
            ui.horizontal_wrapped(|ui| {
                ui.label("再录制");
                ui.add(egui::DragValue::new(seconds).range(2..=86400).suffix(" 秒"));
                if ui.button("5 秒后换目录").clicked() {
                    *seconds = 5;
                }
            });
            ui.weak("从媒体进程接受安排起，按已写入的录像进度计时。");
        }
        Some(Trigger::LowSpace { headroom_mib }) => {
            ui.horizontal_wrapped(|ui| {
                ui.label("比预留多");
                ui.add(
                    egui::DragValue::new(headroom_mib)
                        .range(64..=65536)
                        .suffix(" MiB"),
                );
                ui.label("时换目录");
            });
            let threshold = (u64::from(scope.source.reserve_mib) + u64::from(*headroom_mib)) * MIB;
            ui.label(format!(
                "原目录可用空间降至 {} MiB 时触发，请选另一块磁盘。",
                threshold / MIB
            ));
            if checked.free.is_none_or(|free| free <= threshold) {
                ui.colored_label(
                    ui.visuals().warn_fg_color,
                    "目标可用空间未知或未超过触发值，请更换目录或调整余量。",
                );
                return false;
            }
            match r["free_bytes"].as_u64() {
                None => {
                    ui.weak("正在等待原目录的空间读数。");
                    return false;
                }
                Some(n) if n <= threshold => {
                    ui.colored_label(
                        ui.visuals().warn_fg_color,
                        "原目录已达触发值，确认后将等待关键帧。",
                    );
                }
                _ => {}
            }
            ui.weak("原盘突然写满仍可能停止录制。请留出足够空间，等待关键帧和上一段收尾。");
        }
    }
    ui.weak(
        "仅本次录制有效。后台也会执行。普通分段继续计时，暂停、停止或断源会取消尚未触发的安排。",
    );
    true
}

#[derive(Default)]
pub(crate) struct Panel {
    trigger: Option<Trigger>,
    scope: Option<Scope>,
    pending: Option<mpsc::Receiver<Outcome>>,
    checked: Outcome,
}
impl Panel {
    fn choose(&mut self, ctx: &egui::Context, scope: Scope) {
        let (tx, rx) = mpsc::channel();
        self.scope = Some(scope.clone());
        self.trigger = None;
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
                        ui.weak("画幅、混音和格式保持不变。请先确认目标磁盘可用。");
                        let allowed = conditions(ui,&mut self.trigger,&scope,checked,r);
                        let backup=self.trigger==Some(Trigger::StorageFault);
                        if !backup {ui.weak("已有文件留在原处。后续分段和新保存的即时回放使用新目录。");}
                        if let Some(n)=scope.split.keep_recent {
                            let message=if backup {
                                format!("故障发生后不再清理原有分段。备用目录重新计算滚动保留，仅保留最近 {n} 个完整分段及额外保护的文件。")
                            } else {
                                format!("新旧目录合计只保留最近 {n} 个完整分段。更早的未保护文件会被永久删除。")
                            };
                            ui.colored_label(ui.visuals().warn_fg_color,message);
                        }
                        if !fresh {ui.weak("检查超过 30 秒，请重新选取并试写。");}
                        ui.horizontal_wrapped(|ui| {
                            let label=if backup {"确认启用备用目录"}else if self.trigger.is_some() {"确认自动换目录"}else{"确认换目录续录"};
                            if ui.add_enabled(enabled && fresh && allowed,egui::Button::new(label)).clicked(){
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
                    plan: self.trigger.map(|trigger| Plan {
                        trigger,
                        canonical: checked.canonical.clone(),
                    }),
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
