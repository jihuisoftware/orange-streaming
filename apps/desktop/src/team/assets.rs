use super::{Failure, client_for, endpoint};
use eframe::egui;
use orange_avatar::{Asset, BUNDLE_LIMIT, Pack};
use orange_program::team::{Action, AssetVersion, Reply, Role, Room};
use reqwest::StatusCode;
use std::{sync::mpsc, time::Duration};

pub(super) enum Done {
    Published(AssetVersion),
    Rehearsal(Box<Room>),
}
pub(super) struct Library {
    page: Vec<AssetVersion>,
    more: bool,
    cursors: Vec<String>,
    transfer: Option<mpsc::Receiver<Result<Done, Failure>>>,
}
impl Default for Library {
    fn default() -> Self {
        Self {
            page: vec![],
            more: false,
            cursors: vec![String::new()],
            transfer: None,
        }
    }
}
fn rejected(s: StatusCode) -> Failure {
    Failure {
        status: Some(s),
        text: match s {
            StatusCode::UNAUTHORIZED => "成员口令已失效",
            StatusCode::FORBIDDEN => "该成员没有发布权限",
            StatusCode::CONFLICT => "团队库中已有同标识、同版本的其他内容，请在制作端提升版本号",
            StatusCode::NOT_FOUND => "团队库中找不到该版本",
            StatusCode::TOO_MANY_REQUESTS => "素材传输繁忙，请稍后重试",
            StatusCode::PAYLOAD_TOO_LARGE => "角色包超出大小上限",
            StatusCode::UNPROCESSABLE_ENTITY => "服务端未通过角色包的内容、摘要或实际渲染检查",
            _ => "团队素材传输失败",
        }
        .into(),
    }
}
pub(super) async fn publish(base: &str, key: &str, asset: &Asset) -> Result<AssetVersion, Failure> {
    let mut url = endpoint(base)?;
    // An early denial can close an HTTP/1 upload while the client is still writing.
    // Check the current seat before reading or sending the file. The upload handler
    // independently checks it again before it commits the version.
    let Reply::Workspace(current) =
        super::call(url.clone(), key.to_owned(), Action::Workspace).await?
    else {
        return Err(Failure::message("团队身份响应无效"));
    };
    if current.member.role == Role::Viewer {
        return Err(rejected(StatusCode::FORBIDDEN));
    }
    let pack = asset.read().map_err(|e| Failure::message(&e.to_string()))?;
    let digest = pack.digest();
    let mut bytes = vec![];
    pack.write_bundle(&mut bytes)
        .map_err(|_| Failure::message("角色包编码失败"))?;
    url.set_path(&format!("/v1/team/assets/{digest}"));
    let response = client_for(&url, Duration::from_secs(120))?
        .post(url)
        .bearer_auth(key)
        .header(
            "content-type",
            "application/vnd.orange-streaming.character-pack.v1",
        )
        .body(bytes)
        .send()
        .await
        .map_err(|_| Failure::message("上传中断，可重试同一版本"))?;
    if !response.status().is_success() {
        return Err(rejected(response.status()));
    }
    let receipt = bounded_body(response, 64 * 1024).await?;
    let item: AssetVersion =
        serde_json::from_slice(&receipt).map_err(|_| Failure::message("团队素材确认无效"))?;
    if item.digest != digest {
        return Err(Failure::message("发布确认的摘要不匹配"));
    }
    Ok(item)
}
pub(super) async fn fetch(base: &str, key: &str, item: &AssetVersion) -> Result<Pack, Failure> {
    if item.digest.len() != 64 || !item.digest.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err(Failure::message("团队素材摘要无效"));
    }
    let mut url = endpoint(base)?;
    url.set_path(&format!("/v1/team/assets/{}", item.digest));
    let response = client_for(&url, Duration::from_secs(120))?
        .get(url)
        .bearer_auth(key)
        .send()
        .await
        .map_err(|_| Failure::message("素材下载失败"))?;
    if !response.status().is_success() {
        return Err(rejected(response.status()));
    }
    let bytes = bounded_body(response, BUNDLE_LIMIT).await?;
    let pack = Pack::from_bundle(&bytes).map_err(|e| Failure::message(&e.to_string()))?;
    if pack.digest() != item.digest {
        return Err(Failure::message("下载角色校验失败"));
    }
    Ok(pack)
}
pub(super) async fn bounded_body(
    mut response: reqwest::Response,
    limit: usize,
) -> Result<Vec<u8>, Failure> {
    let mut bytes = vec![];
    while let Some(chunk) = response
        .chunk()
        .await
        .map_err(|_| Failure::message("素材传输中断"))?
    {
        if chunk.len() > limit - bytes.len() {
            return Err(Failure::message("团队素材响应超出大小预算"));
        }
        bytes.extend_from_slice(&chunk);
    }
    Ok(bytes)
}
impl Library {
    pub fn busy(&self) -> bool {
        self.transfer.is_some()
    }
    pub fn first(&mut self) -> Action {
        self.cursors = vec![String::new()];
        Action::Assets {
            after: String::new(),
        }
    }
    pub fn set(&mut self, page: Vec<AssetVersion>, more: bool) {
        self.page = page;
        self.more = more;
    }
    pub fn poll(&mut self) -> Option<Result<Done, Failure>> {
        let result = match self.transfer.as_ref()?.try_recv() {
            Ok(r) => r,
            Err(mpsc::TryRecvError::Empty) => return None,
            Err(_) => Err(Failure::message("素材传输任务已退出")),
        };
        self.transfer = None;
        Some(result)
    }
    pub fn copy(&mut self, ctx: egui::Context, base: String, key: String, room: Box<Room>) {
        self.begin(ctx, async move {
            let item = room
                .asset
                .as_ref()
                .ok_or_else(|| Failure::message("请选择团队角色"))?;
            let pack = fetch(&base, &key, item).await?;
            pack.load().map_err(|e| Failure::message(&e.to_string()))?;
            let library = orange_sessions::user_data()
                .map_err(|e| Failure::message(&e.to_string()))?
                .join("characters");
            crate::profile::exists(&library, true).map_err(|e| Failure::message(&e.to_string()))?;
            pack.install(&library)
                .map_err(|e| Failure::message(&e.to_string()))?;
            Ok(Done::Rehearsal(room))
        });
    }
    fn begin(
        &mut self,
        ctx: egui::Context,
        work: impl Future<Output = Result<Done, Failure>> + Send + 'static,
    ) {
        let (tx, rx) = mpsc::channel();
        self.transfer = Some(rx);
        std::thread::spawn(move || {
            let result = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
                .map_err(|_| Failure::message("无法初始化传输任务"))
                .and_then(|rt| rt.block_on(work));
            let _ = tx.send(result);
            ctx.request_repaint();
        });
    }
    pub fn show(
        &mut self,
        ui: &mut egui::Ui,
        role: Role,
        room: Option<&Room>,
        local: Option<&Asset>,
        base: &str,
        key: &str,
    ) -> Option<Action> {
        let mut op = None;
        ui.horizontal_wrapped(|ui| {
            if local.is_none() && role != Role::Viewer {
                ui.weak("选择本机角色后可发布到团队。");
            }
            if ui.button("读取团队角色库").clicked() {
                op = Some(self.first());
            }
            if role != Role::Viewer
                && let Some(local) = local
                && ui.button("发布本机当前角色到团队").clicked()
            {
                let (base, key, asset) = (base.to_owned(), key.to_owned(), local.clone());
                self.begin(ui.ctx().clone(), async move {
                    publish(&base, &key, &asset).await.map(Done::Published)
                });
            }
        });
        for item in &self.page {
            ui.group(|ui| {
                ui.strong(format!(
                    "{} · v{} · {}",
                    item.name, item.version, item.format
                ));
                ui.label(format!(
                    "{} · {:.2} MiB",
                    item.asset_id,
                    item.bytes as f64 / 1048576.
                ));
                ui.label(&item.attribution);
                if let Some(r) = room
                    && role != Role::Viewer
                    && ui
                        .add_enabled(
                            r.asset.as_ref().is_none_or(|a| a.digest != item.digest),
                            egui::Button::new(format!("用于「{}」下一场", r.draft.title)),
                        )
                        .clicked()
                {
                    op = Some(Action::ChooseAsset {
                        id: r.id,
                        revision: r.revision,
                        digest: Some(item.digest.clone()),
                    });
                }
            });
        }
        ui.horizontal(|ui| {
            if ui
                .add_enabled(self.cursors.len() > 1, egui::Button::new("上一页角色"))
                .clicked()
            {
                self.cursors.pop();
                op = Some(Action::Assets {
                    after: self.cursors.last().unwrap().clone(),
                });
            }
            if self.more
                && ui.button("下一页角色").clicked()
                && let Some(last) = self.page.last()
            {
                self.cursors.push(last.digest.clone());
                op = Some(Action::Assets {
                    after: last.digest.clone(),
                });
            }
        });
        op
    }
}
