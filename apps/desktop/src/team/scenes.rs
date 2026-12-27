use super::{Failure, client_for, endpoint};
use eframe::egui;
use orange_program::{
    scene::ImageStore,
    team::{Action, Role, Room, SCENE_MIME, SCENE_TRANSFER_LIMIT, SceneVersion},
};
use reqwest::StatusCode;
use sha2::{Digest, Sha256};
use std::{
    path::{Path, PathBuf},
    sync::mpsc,
    time::Duration,
};
use tokio::io::AsyncWriteExt;
use tokio_util::io::ReaderStream;

struct Package {
    file: tempfile::NamedTempFile,
    meta: SceneVersion,
}
enum Done {
    Ready(Package),
    Published(SceneVersion),
    Downloaded(PathBuf),
}
fn error(status: StatusCode) -> Failure {
    Failure {
        status: Some(status),
        text: match status {
            StatusCode::FORBIDDEN => "当前成员没有发布场景权限",
            StatusCode::UNAUTHORIZED => "成员口令已失效",
            StatusCode::NOT_FOUND => "找不到该团队场景版本，请刷新列表",
            StatusCode::UNPROCESSABLE_ENTITY => "场景包或依赖素材未通过验证",
            StatusCode::TOO_MANY_REQUESTS => "场景传输繁忙，请稍后重试",
            StatusCode::PAYLOAD_TOO_LARGE => "场景包过大，请缩减媒体素材",
            _ => "场景传输失败，请检查网络和服务版本",
        }
        .into(),
    }
}
fn inspect(path: &Path) -> Result<Package, Failure> {
    use std::io::{Read, Write};
    let invalid = || Failure::message("无法读取或校验场景包，请重新导出");
    let mut src = std::fs::File::open(path).map_err(|_| invalid())?;
    let mut file = tempfile::NamedTempFile::new().map_err(|_| invalid())?;
    let mut buffer = vec![0; 256 * 1024];
    let mut hash = Sha256::new();
    let mut bytes = 0u64;
    loop {
        let n = src.read(&mut buffer).map_err(|_| invalid())?;
        if n == 0 {
            break;
        }
        bytes += n as u64;
        if bytes > SCENE_TRANSFER_LIMIT {
            return Err(error(StatusCode::PAYLOAD_TOO_LARGE));
        }
        file.write_all(&buffer[..n]).map_err(|_| invalid())?;
        hash.update(&buffer[..n]);
    }
    file.flush().map_err(|_| invalid())?;
    let temp = tempfile::tempdir().map_err(|_| invalid())?;
    let s = ImageStore::new(temp.path())
        .import_scene(file.path())
        .map_err(Failure::message)?;
    let meta = SceneVersion {
        digest: format!("{:x}", hash.finalize()),
        name: s.name.clone(),
        bytes: bytes as i64,
        layers: s.layers.len() as i32,
        media_files: s.media_files().len() as i32,
        host: s.host().map(str::to_owned),
        needs_capture: s.layers.iter().any(|l| l.needs_capture()),
    };
    Ok(Package { file, meta })
}
fn address(base: &str, digest: &str) -> Result<reqwest::Url, Failure> {
    let mut url = endpoint(base)?;
    if digest.len() != 64 || !digest.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err(Failure::message("场景版本标识无效"));
    }
    url.set_path(&format!("/v1/team/scenes/{digest}"));
    Ok(url)
}
async fn publish(base: String, key: String, package: Package) -> Result<Done, Failure> {
    let url = address(&base, &package.meta.digest)?;
    let file = package
        .file
        .reopen()
        .map_err(|_| Failure::message("无法读取待发布副本"))?;
    let body = reqwest::Body::wrap_stream(ReaderStream::with_capacity(
        tokio::fs::File::from_std(file),
        256 * 1024,
    ));
    let reply = client_for(&url, Duration::from_secs(1800))?
        .post(url)
        .bearer_auth(key)
        .header("content-type", SCENE_MIME)
        .header("content-length", package.meta.bytes)
        .body(body)
        .send()
        .await
        .map_err(|_| Failure::message("场景上传中断，重试相同文件不会重复发布"))?;
    if !reply.status().is_success() {
        return Err(error(reply.status()));
    }
    let response = super::assets::bounded_body(reply, 65536).await?;
    let meta: SceneVersion =
        serde_json::from_slice(&response).map_err(|_| Failure::message("发布响应格式错误"))?;
    if meta != package.meta {
        return Err(Failure::message("服务端场景版本与本地副本不符"));
    }
    Ok(Done::Published(meta))
}
async fn fetch(
    base: String,
    key: String,
    item: SceneVersion,
    path: PathBuf,
) -> Result<Done, Failure> {
    let temp = download(
        &base,
        &key,
        &item,
        path.parent()
            .ok_or_else(|| Failure::message("保存路径无效"))?,
    )
    .await?;
    temp.persist_noclobber(&path)
        .map_err(|_| Failure::message("无法保存场景，请选择尚不存在的文件名"))?;
    Ok(Done::Downloaded(path))
}

async fn download(
    base: &str,
    key: &str,
    item: &SceneVersion,
    dir: &Path,
) -> Result<tempfile::NamedTempFile, Failure> {
    let url = address(base, &item.digest)?;
    let mut response = client_for(&url, Duration::from_secs(1800))?
        .get(url)
        .bearer_auth(key)
        .send()
        .await
        .map_err(|_| Failure::message("场景下载中断"))?;
    if !response.status().is_success() {
        return Err(error(response.status()));
    }
    let invalid = || Failure::message("下载不完整、摘要不符或本机空间不足，未保存文件");
    if item.bytes <= 0 || item.bytes as u64 > SCENE_TRANSFER_LIMIT {
        return Err(invalid());
    }
    let temp = tempfile::NamedTempFile::new_in(dir).map_err(|_| invalid())?;
    let mut f = tokio::fs::File::from_std(temp.reopen().map_err(|_| invalid())?);
    let mut hash = Sha256::new();
    let mut n = 0;
    while let Some(data) = response.chunk().await.map_err(|_| invalid())? {
        n += data.len() as i64;
        if n > item.bytes {
            return Err(invalid());
        }
        f.write_all(&data).await.map_err(|_| invalid())?;
        hash.update(&data);
    }
    f.flush().await.map_err(|_| invalid())?;
    f.sync_all().await.map_err(|_| invalid())?;
    drop(f);
    if n != item.bytes || format!("{:x}", hash.finalize()) != item.digest {
        return Err(invalid());
    }
    Ok(temp)
}

/// Only the metadata is exposed in the confirmation view. Each download
/// requires fresh authorization, even if the desk displayed it earlier.
#[derive(Clone)]
pub(crate) struct Source {
    base: String,
    key: String,
    pub(crate) versions: Vec<SceneVersion>,
}
impl super::Panel {
    pub(crate) fn source(&self, room: &Room) -> Option<Source> {
        let primary = room.scene.clone()?;
        let mut versions = vec![primary];
        versions.extend(room.backup.clone());
        Some(Source {
            base: self.base.clone(),
            key: self.token.clone(),
            versions,
        })
    }
}
impl Source {
    pub(crate) fn import(
        &self,
        root: &Path,
        mut cancel: tokio::sync::oneshot::Receiver<()>,
    ) -> Result<Vec<orange_program::scene::Scene>, String> {
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .map_err(|_| "无法启动下载")?;
        let store = ImageStore::new(root);
        let mut list = Vec::new();
        for item in &self.versions {
            let file = rt.block_on(async {
                tokio::select! {
                    biased;
                    _=&mut cancel=> Err("已取消排练场景下载".to_owned()),
                    result=download(&self.base,&self.key,item,root)=>result.map_err(|e|e.text)
                }
            })?;
            let scene = store.import_scene(file.path())?;
            if scene.name != item.name
                || scene.layers.len() as i32 != item.layers
                || scene.host() != item.host.as_deref()
                || scene.media_files().len() as i32 != item.media_files
                || scene.layers.iter().any(|l| l.needs_capture()) != item.needs_capture
            {
                return Err("场景资料与所选版本不符".into());
            }
            list.push(scene);
        }
        if !matches!(
            cancel.try_recv(),
            Err(tokio::sync::oneshot::error::TryRecvError::Empty)
        ) {
            return Err("已取消排练场景下载".into());
        }
        Ok(list)
    }
}
#[derive(Default)]
pub(super) struct Library {
    page: Vec<SceneVersion>,
    cursors: Vec<String>,
    more: bool,
    package: Option<Package>,
    pending: Option<mpsc::Receiver<Result<Done, Failure>>>,
    cancel: Option<tokio::sync::oneshot::Sender<()>>,
}
impl Library {
    pub fn busy(&self) -> bool {
        self.pending.is_some()
    }
    pub fn set(&mut self, page: Vec<SceneVersion>, more: bool) {
        self.page = page;
        self.more = more;
    }
    fn begin(
        &mut self,
        ctx: &egui::Context,
        work: impl Future<Output = Result<Done, Failure>> + Send + 'static,
    ) {
        let (tx, rx) = mpsc::channel();
        self.pending = Some(rx);
        let (stop, mut cancelled) = tokio::sync::oneshot::channel();
        self.cancel = Some(stop);
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let result=tokio::runtime::Builder::new_current_thread().enable_all().build()
                .map_err(|_|Failure::message("无法初始化传输任务")).and_then(|rt|rt.block_on(async{
                    tokio::select!{
                        _=&mut cancelled=>Err(Failure::message("已取消场景传输，发布结果请刷新核对")),
                        result=work=>result,
                    }
                }));
            let _ = tx.send(result);
            ctx.request_repaint();
        });
    }
    pub fn poll(&mut self, status: &mut String) -> Result<Option<Action>, Failure> {
        let Some(rx) = &self.pending else {
            return Ok(None);
        };
        let result = match rx.try_recv() {
            Ok(result) => result,
            Err(mpsc::TryRecvError::Empty) => return Ok(None),
            Err(_) => Err(Failure::message("场景任务中断")),
        };
        self.pending = None;
        self.cancel = None;
        match result? {
            Done::Ready(package) => {
                self.package = Some(package);
                status.clear();
            }
            Done::Published(v) => {
                *status = format!("已发布场景「{}」，选择主场景后才用于新排期", v.name);
                self.cursors.clear();
                return Ok(Some(Action::Scenes {
                    after: String::new(),
                }));
            }
            Done::Downloaded(path) => {
                *status = format!("已保存到 {}，可在直播中控导入", path.display())
            }
        }
        Ok(None)
    }
    pub fn progress(&mut self, ui: &mut egui::Ui) {
        if self.busy() {
            ui.horizontal(|ui| {
                ui.spinner();
                ui.label("正在传输或校验场景…");
                if ui.button("取消场景任务").clicked()
                    && let Some(cancel) = self.cancel.take()
                {
                    let _ = cancel.send(());
                }
            });
        }
    }
    pub fn show(
        &mut self,
        ui: &mut egui::Ui,
        role: Role,
        room: Option<&Room>,
        base: &str,
        token: &str,
    ) -> Option<Action> {
        let mut action = None;
        let edit = role != Role::Viewer;
        ui.label(
            "在「直播中控 → 场景制作」导出场景包，可在这里发布给团队并为已打开的房间选择主场景。",
        );
        ui.horizontal_wrapped(|ui| {
            if ui.button("读取团队场景").clicked() {
                self.cursors.clear();
                action = Some(Action::Scenes {
                    after: String::new(),
                });
            }
            if edit
                && ui.button("选择场景包…").clicked()
                && let Some(file) = rfd::FileDialog::new()
                    .add_filter("Orange 场景", &["orange-scene"])
                    .pick_file()
            {
                self.package = None;
                self.begin(ui.ctx(), async move {
                    tokio::task::spawn_blocking(move || inspect(&file))
                        .await
                        .map_err(|_| Failure::message("检查场景包失败"))?
                        .map(Done::Ready)
                });
            }
        });
        if edit && let Some(p) = &self.package {
            ui.strong(format!(
                "待发布「{}」· {} 个图层 · {:.2} MiB",
                p.meta.name,
                p.meta.layers,
                p.meta.bytes as f64 / 1048576.
            ));
            ui.colored_label(
                ui.visuals().warn_fg_color,
                "团队成员将能下载未遮挡的原始素材，包括隐藏图层、音轨与文件元数据。发布后该版本不可覆盖。",
            );
            if ui.button("确认发布到当前团队").clicked() {
                let p = self.package.take().unwrap();
                self.begin(ui.ctx(), publish(base.into(), token.trim().into(), p));
            } else if ui.button("放弃发布").clicked() {
                self.package = None;
            }
        }
        if let Some(r) = room {
            ui.strong(format!(
                "房间「{}」· 主场景 {} · 备用 {}",
                r.draft.title,
                r.scene.as_ref().map_or("整屏角色", |v| v.name.as_str()),
                r.backup
                    .as_ref()
                    .map_or("默认暂停画面", |v| v.name.as_str())
            ));
            if edit && r.scene.is_some() {
                if ui.small_button("恢复整屏角色模式").clicked() {
                    action = Some(Action::ChooseScenes {
                        id: r.id,
                        revision: r.revision,
                        scene: None,
                        backup: None,
                    });
                }
                if r.backup.is_some() && ui.small_button("改用默认暂停画面").clicked() {
                    action = Some(Action::ChooseScenes {
                        id: r.id,
                        revision: r.revision,
                        scene: r.scene.as_ref().map(|p| p.digest.clone()),
                        backup: None,
                    });
                }
            }
        }
        ui.weak("选择只影响新的排期。备用场景会静音循环。使用本机来源的主场景须先在播出节点授权。");
        let mut download = None;
        for v in &self.page {
            ui.push_id(&v.digest, |ui| {
                ui.group(|ui| {
                    ui.label(format!(
                        "{} · {} 层 · {:.2} MiB",
                        v.name,
                        v.layers,
                        v.bytes as f64 / 1048576.
                    ));
                    ui.monospace(&v.digest);
                    if v.needs_capture {
                        ui.weak("请在对应线路的节点运行 playout 并用 --bind-scene 绑定上述摘要。首帧将从静音备用开始。");
                    }
                    if let Some(host) = &v.host {
                        ui.weak(format!("排期需匹配角色版本 {host}"));
                    }
                    ui.horizontal_wrapped(|ui| {
                        if ui.button("下载场景包").clicked()
                            && let Some(path) = rfd::FileDialog::new()
                                .add_filter("Orange 场景", &["orange-scene"])
                                .set_file_name("team.orange-scene")
                                .save_file()
                        {
                            download = Some((v.clone(), path));
                        }
                        if let Some(r) = room
                            && edit
                        {
                            let primary = r.scene.as_ref().map(|s| s.digest.clone());
                            if ui.button("设为主场景").clicked() {
                                action = Some(Action::ChooseScenes {
                                    id: r.id,
                                    revision: r.revision,
                                    scene: Some(v.digest.clone()),
                                    backup: r
                                        .backup
                                        .as_ref()
                                        .filter(|b| b.digest != v.digest)
                                        .map(|b| b.digest.clone()),
                                });
                            }
                            if !v.needs_capture && v.host.is_none()
                                && primary.as_ref().is_some_and(|d| *d != v.digest)
                                && ui.button("设为静音备用").clicked()
                            {
                                action = Some(Action::ChooseScenes {
                                    id: r.id,
                                    revision: r.revision,
                                    scene: primary,
                                    backup: Some(v.digest.clone()),
                                });
                            }
                        }
                    });
                });
            });
        }
        if let Some((meta, path)) = download {
            self.begin(
                ui.ctx(),
                fetch(base.into(), token.trim().into(), meta, path),
            );
        }
        ui.horizontal(|ui| {
            if !self.cursors.is_empty() && ui.button("上一页").clicked() {
                self.cursors.pop();
                action = Some(Action::Scenes {
                    after: self.cursors.last().cloned().unwrap_or_default(),
                });
            }
            if self.more
                && ui.button("下一页").clicked()
                && let Some(v) = self.page.last()
            {
                self.cursors.push(v.digest.clone());
                action = Some(Action::Scenes {
                    after: v.digest.clone(),
                });
            }
        });
        action
    }
}

#[cfg(test)]
pub(super) async fn check_client(
    base: &str,
    operator: &str,
    viewer: &str,
    dir: &Path,
) -> (String, String) {
    let input = dir.join("示例.orange-scene");
    let output = dir.join("下载.orange-scene");
    let bytes = include_bytes!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/templates/OrangeLive.orange-scene"
    ));
    std::fs::write(&input, bytes).unwrap();
    let upload = inspect(&input).unwrap();
    assert_eq!(upload.meta.layers, 7);
    assert_eq!(upload.meta.media_files, 1);
    assert!(!upload.meta.needs_capture);
    std::fs::write(&input, b"changed after selection").unwrap();
    let Done::Published(item) = publish(base.into(), operator.into(), upload).await.unwrap() else {
        panic!()
    };
    let Done::Downloaded(file) = fetch(base.into(), viewer.into(), item.clone(), output.clone())
        .await
        .unwrap()
    else {
        panic!()
    };
    assert_eq!(std::fs::read(file).unwrap(), bytes);
    let primary = item.digest.clone();
    assert!(
        fetch(base.into(), viewer.into(), item, input.clone())
            .await
            .is_err()
    );
    assert_eq!(std::fs::read(input).unwrap(), b"changed after selection");
    let file = dir.join("standby.orange-scene");
    let template = include_bytes!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/templates/OrangeDawn.orange-scene"
    ));
    let mut backup = ImageStore::new(dir)
        .import_scene_from(&template[..])
        .unwrap();
    backup.name = "本地备用卡".into();
    ImageStore::new(dir).export_scene(&backup, &file).unwrap();
    let Done::Published(secondary) = publish(base.into(), operator.into(), inspect(&file).unwrap())
        .await
        .unwrap()
    else {
        panic!()
    };
    eprintln!("Desktop confirmed immutable scene bytes, streaming download and no-clobber.");
    (primary, secondary.digest)
}
#[test]
fn bundled_scene_is_verified_before_publication() {
    let file = Path::new(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/templates/OrangeLive.orange-scene"
    ));
    let info = inspect(file).unwrap().meta;
    assert_eq!(info.name, "小橘直播间");
    assert_eq!(info.layers, 7);
    assert!(!info.needs_capture);
    assert_eq!(info.media_files, 1);
    let dir = tempfile::tempdir().unwrap();
    let invalid = dir.path().join("bad.orange-scene");
    std::fs::write(&invalid, b"bad scene bytes").unwrap();
    assert!(inspect(&invalid).is_err());
}
