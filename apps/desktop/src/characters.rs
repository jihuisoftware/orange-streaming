use crate::room::{Room, RoomStore};
use eframe::egui;
use orange_avatar::{Asset, FrameRequest, Pack, Session};
use serde_json::Value;
use std::io;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::mpsc;
use std::time::{Duration, Instant};
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
use tokio::process::{Child, ChildStdin, ChildStdout, Command};
use tokio::sync::watch;
use tokio::time::timeout;

type Result<T> = orange_avatar::Result<T>;
const W: u32 = 640;
const H: u32 = 360;

#[derive(Clone)]
pub(crate) struct Entry {
    pub key: String,
    pub name: String,
    pub asset: Asset,
}
pub(crate) fn library_path() -> Result<PathBuf> {
    let base = std::env::var_os("LOCALAPPDATA").ok_or("missing LOCALAPPDATA")?;
    Ok(PathBuf::from(base)
        .join("Orange Streaming")
        .join("characters"))
}

#[derive(Clone)]
struct Request {
    asset: Asset,
    pose: FrameRequest,
    generation: u64,
}
struct Worker {
    animated: bool,
    child: Child,
    input: ChildStdin,
    output: BufReader<ChildStdout>,
    asset: Asset,
}
impl Worker {
    async fn open(exe: &Path, asset: &Asset) -> Result<Self> {
        let mut child = Command::new(exe)
            .creation_flags(0x08000000)
            .kill_on_drop(true)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()?;
        let mut input = child.stdin.take().ok_or("renderer missing stdin")?;
        let mut output = BufReader::new(child.stdout.take().ok_or("renderer missing stdout")?);
        let mut init = serde_json::to_vec(&Session {
            additional: vec![],
            asset: asset.clone(),
            width: W,
            height: H,
        })?;
        init.push(b'\n');
        input.write_all(&init).await?;
        input.flush().await?;
        let mut header = Vec::new();
        (&mut output)
            .take(8192)
            .read_until(b'\n', &mut header)
            .await?;
        let ready: Value = serde_json::from_slice(&header)?;
        if ready["version"] != 1 || ready["format"] != "RGBA8" || !ready["ready"].is_string() {
            return Err(ready["error"]
                .as_str()
                .unwrap_or("渲染进程初始化失败")
                .to_owned()
                .into());
        }
        Ok(Self {
            animated: ready["animated"].as_bool().unwrap_or(false),
            child,
            input,
            output,
            asset: asset.clone(),
        })
    }
    async fn frame(&mut self, request: FrameRequest) -> Result<PreviewFrame> {
        let mut msg = serde_json::to_vec(&request)?;
        msg.push(b'\n');
        self.input.write_all(&msg).await?;
        self.input.flush().await?;
        if self.output.read_u64_le().await? != request.sample_48k {
            return Err("渲染帧时标不匹配".into());
        }
        let mut bytes = vec![0; (W * H * 4) as usize];
        self.output.read_exact(&mut bytes).await?;
        Ok(PreviewFrame {
            animated: self.animated,
            image: egui::ColorImage::from_rgba_unmultiplied([W as usize, H as usize], &bytes),
        })
    }
}
impl Drop for Worker {
    fn drop(&mut self) {
        let _ = self.child.start_kill();
    }
}

struct Preview {
    requests: watch::Sender<Option<Request>>,
    results: watch::Receiver<Option<(u64, Result<PreviewFrame>)>>,
}
struct PreviewFrame {
    animated: bool,
    image: egui::ColorImage,
}
impl Preview {
    fn open(ctx: &egui::Context) -> Result<Self> {
        let exe = std::env::current_exe()?.with_file_name("orange-avatar-worker.exe");
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()?;
        let (requests, mut changes) = watch::channel::<Option<Request>>(None);
        let (tx, results) = watch::channel(None);
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            rt.block_on(async move {
                let mut worker: Option<Worker> = None;
                while changes.changed().await.is_ok() {
                    let req = changes.borrow_and_update().clone();
                    let Some(req) = req else {
                        worker = None;
                        continue;
                    };
                    let result = timeout(Duration::from_secs(10), async {
                        if worker.as_ref().is_none_or(|w| w.asset != req.asset) {
                            worker = Some(Worker::open(&exe, &req.asset).await?);
                        }
                        worker.as_mut().unwrap().frame(req.pose).await
                    })
                    .await
                    .unwrap_or_else(|_| {
                        Err(io::Error::new(io::ErrorKind::TimedOut, "渲染进程响应超时").into())
                    });
                    if result.is_err() {
                        worker = None;
                    }
                    tx.send_replace(Some((req.generation, result)));
                    ctx.request_repaint();
                }
            })
        });
        Ok(Self { requests, results })
    }
}

pub struct Characters {
    animated: bool,
    last_tick: u64,
    catalog: Vec<Entry>,
    selected: usize,
    preview: Preview,
    texture: Option<egui::TextureHandle>,
    last_pose: Option<(u8, bool, bool)>,
    generation: u64,
    time: Instant,
    greet_until: Option<Instant>,
    importing: Option<mpsc::Receiver<Result<Imported>>>,
    status: String,
    render_error: Option<String>,
}
struct Imported {
    id: String,
    version: String,
    name: String,
    digest: String,
}

#[cfg(test)]
mod tests;
impl Characters {
    pub fn program_sample(&self) -> u64 {
        (self.time.elapsed().as_micros() * 48 / 1000) as u64
    }
    pub fn name(&self) -> &str {
        &self.catalog[self.selected].name
    }
    pub fn asset(&self) -> &Asset {
        &self.catalog[self.selected].asset
    }
    pub fn key(&self) -> &str {
        &self.catalog[self.selected].key
    }
    pub fn invalidate_pose(&mut self) {
        self.generation = self.generation.wrapping_add(1);
        self.last_pose = None;
    }
    pub fn open(store: &RoomStore, context: &egui::Context) -> Result<Self> {
        let (catalog, key) = store.characters()?;
        let selected = catalog.iter().position(|e| e.key == key).unwrap_or(0);
        Ok(Self {
            catalog,
            animated: false,
            last_tick: 0,
            selected,
            preview: Preview::open(context)?,
            texture: None,
            last_pose: None,
            generation: 0,
            time: Instant::now(),
            greet_until: None,
            importing: None,
            status: String::new(),
            render_error: None,
        })
    }
    fn reset(&mut self) {
        self.animated = false;
        self.generation = self.generation.wrapping_add(1);
        self.last_pose = None;
        self.texture = None;
        self.render_error = None;
    }
    pub fn suspend(&mut self) {
        self.preview.requests.send_replace(None);
        self.reset();
    }
    fn choose(&mut self, store: &mut RoomStore, room: &mut Room, index: usize) {
        match store.choose_character(room, &self.catalog[index].key) {
            Ok(()) => {
                self.selected = index;
                self.reset();
            }
            Err(e) => self.status = e.to_string(),
        }
    }
    pub fn controls(&mut self, ui: &mut egui::Ui, store: &mut RoomStore, room: &mut Room) {
        let mut pick = self.selected;
        egui::ComboBox::from_label("角色")
            .selected_text(&self.catalog[pick].name)
            .show_ui(ui, |ui| {
                for (i, entry) in self.catalog.iter().enumerate() {
                    ui.selectable_value(&mut pick, i, &entry.name);
                }
            });
        if pick != self.selected {
            self.choose(store, room, pick);
        }
        ui.horizontal(|ui| {
            if ui
                .add_enabled(self.importing.is_none(), egui::Button::new("导入角色包"))
                .clicked()
                && let Some(path) = rfd::FileDialog::new()
                    .add_filter("角色清单", &["json"])
                    .set_file_name("character.json")
                    .pick_file()
            {
                let (tx, rx) = mpsc::channel();
                self.importing = Some(rx);
                self.status = "正在校验素材…".into();
                let ctx = ui.ctx().clone();
                std::thread::spawn(move || {
                    let result = (|| {
                        if path.file_name().and_then(|s| s.to_str()) != Some("character.json") {
                            return Err("请选择 character.json 清单".into());
                        }
                        let pack = Pack::from_directory(path.parent().ok_or("缺少角色目录")?)?;
                        let character = pack.load()?;
                        let digest = pack.install(&library_path()?)?;
                        Ok(Imported {
                            id: character.manifest.id,
                            version: character.manifest.version,
                            name: character.manifest.name,
                            digest,
                        })
                    })();
                    let _ = tx.send(result);
                    ctx.request_repaint();
                });
            }
            if ui.button("打招呼").clicked() {
                self.greet_until = Some(Instant::now() + Duration::from_millis(900));
            }
        });
        let completed = self.importing.as_ref().and_then(|rx| match rx.try_recv() {
            Ok(value) => Some(value),
            Err(mpsc::TryRecvError::Empty) => None,
            Err(mpsc::TryRecvError::Disconnected) => Some(Err("素材校验进程意外退出".into())),
        });
        if let Some(result) = completed {
            self.importing = None;
            let added = result.and_then(|asset| {
                let key =
                    store.add_character(&asset.id, &asset.version, &asset.name, &asset.digest)?;
                self.catalog = store.characters()?.0;
                self.catalog
                    .iter()
                    .position(|e| e.key == key)
                    .ok_or_else(|| "找不到已保存的角色".into())
            });
            match added {
                Ok(i) => {
                    self.status = "已校验并保存角色版本".into();
                    self.choose(store, room, i);
                }
                Err(e) => self.status = format!("导入失败：{e}"),
            }
        }
        if !self.status.is_empty() {
            ui.label(&self.status);
        }
    }
    pub fn paint(
        &mut self,
        ui: &mut egui::Ui,
        rect: egui::Rect,
        mouth: u8,
        speech_sample: Option<u64>,
    ) {
        // Only invalidate a still scene when a visible control changes.
        let ms = self.time.elapsed().as_millis() as u64;
        let blink = ms % 3700 >= 3560;
        let greeting = self.greet_until.is_some_and(|t| t > Instant::now());
        let pose = (mouth, blink, greeting);
        if self.render_error.is_none()
            && (self.last_pose != Some(pose) || self.animated && ms / 40 > self.last_tick)
        {
            self.preview.requests.send_replace(Some(Request {
                asset: self.catalog[self.selected].asset.clone(),
                generation: self.generation,
                pose: FrameRequest {
                    sample_48k: speech_sample.unwrap_or_else(|| self.program_sample()),
                    mouth,
                    blink,
                    greeting,
                    greeting_ms: if greeting {
                        900 - self
                            .greet_until
                            .unwrap()
                            .saturating_duration_since(Instant::now())
                            .as_millis()
                            .min(900) as u32
                    } else {
                        0
                    },
                },
            }));
            self.last_pose = Some(pose);
            self.last_tick = ms / 40;
        }
        if self.preview.results.has_changed().unwrap_or(false) {
            let result = self.preview.results.borrow_and_update();
            if let Some((generation, frame)) = result.as_ref()
                && *generation == self.generation
            {
                match frame {
                    Ok(frame) => {
                        self.animated = frame.animated;
                        match &mut self.texture {
                            Some(tex) => tex.set(frame.image.clone(), egui::TextureOptions::LINEAR),
                            None => {
                                self.texture = Some(ui.ctx().load_texture(
                                    "actor-frame",
                                    frame.image.clone(),
                                    egui::TextureOptions::LINEAR,
                                ))
                            }
                        }
                    }
                    Err(e) => {
                        self.texture = None;
                        self.render_error = Some(format!("角色预览失败：{e}"));
                    }
                }
            }
        }
        let p = ui.painter_at(rect);
        p.rect_filled(rect, 6., egui::Color32::from_rgb(228, 236, 224));
        if let Some(texture) = &self.texture {
            let size = egui::vec2(W as f32, H as f32)
                * (rect.width() / W as f32).min(rect.height() / H as f32);
            p.image(
                texture.id(),
                egui::Rect::from_center_size(rect.center(), size),
                egui::Rect::from_min_max(egui::pos2(0., 0.), egui::pos2(1., 1.)),
                egui::Color32::WHITE,
            );
        }
        if let Some(error) = &self.render_error {
            p.text(
                rect.center(),
                egui::Align2::CENTER_CENTER,
                error,
                egui::FontId::proportional(14.),
                egui::Color32::DARK_RED,
            );
            if ui.button("重试角色预览").clicked() {
                self.reset();
            }
        }
        let until_blink = if blink {
            3700 - ms % 3700
        } else {
            3560 - ms % 3700
        };
        let next = Duration::from_millis(until_blink).min(
            self.greet_until
                .and_then(|t| t.checked_duration_since(Instant::now()))
                .unwrap_or(Duration::MAX),
        );
        ui.ctx().request_repaint_after(if self.animated {
            next.min(Duration::from_millis(40))
        } else {
            next
        });
    }
}
