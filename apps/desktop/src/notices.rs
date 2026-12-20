//! Local, read-only release credits. No browser, room or network access.
use eframe::egui;
use serde::Deserialize;
use sha2::{Digest, Sha256};
use std::{
    collections::BTreeMap,
    fs::File,
    io::Read,
    path::{Path, PathBuf},
    sync::mpsc,
};

const BAD: &str = "发行清单与程序不匹配或声明不完整，请核对原安装包。";
const MISSING: &str = "未找到随包声明。请使用完整安装包，源码构建可单独生成发行清单。";
type Result<T> = std::result::Result<T, &'static str>;

#[derive(Deserialize)]
struct Asset {
    id: String,
    attribution: String,
}
#[derive(Deserialize)]
struct Component {
    name: String,
    version: String,
    license: String,
    notices: BTreeMap<String, String>,
    review: Vec<String>,
    bundled_sqlite: Option<String>,
}
#[derive(Deserialize)]
struct Index {
    format: String,
    profile: String,
    target: String,
    release: String,
    notices_sha256: String,
    components: Vec<Component>,
    characters: Vec<Asset>,
}
struct Catalog {
    index: Index,
    bodies: BTreeMap<String, String>,
}

fn folder() -> Result<PathBuf> {
    let exe = std::env::current_exe().map_err(|_| MISSING)?;
    let dir = exe.parent().ok_or(MISSING)?;
    #[cfg(target_os = "macos")]
    if dir.ends_with("MacOS") {
        return Ok(dir.parent().ok_or(MISSING)?.join("Resources"));
    }
    Ok(dir.into())
}

fn text(path: &Path) -> Result<String> {
    let file = File::open(path).map_err(|_| MISSING)?;
    let mut data = String::new();
    const MAX: u64 = 8 * 1024 * 1024;
    if !file.metadata().map_err(|_| BAD)?.is_file() {
        return Err(BAD);
    }
    file.take(MAX + 1)
        .read_to_string(&mut data)
        .map_err(|_| BAD)?;
    if data.len() as u64 > MAX {
        return Err(BAD);
    }
    Ok(data)
}

fn hash(text: &str) -> String {
    format!("{:x}", Sha256::digest(text.as_bytes()))
}

fn target() -> (&'static str, &'static str) {
    if cfg!(windows) {
        ("windows", "x86_64-pc-windows-msvc")
    } else if cfg!(target_arch = "aarch64") {
        ("aarch64-apple-darwin", "aarch64-apple-darwin")
    } else {
        ("x86_64-apple-darwin", "x86_64-apple-darwin")
    }
}

impl Catalog {
    fn load() -> Result<Self> {
        let dir = folder()?;
        Self::parse(
            &text(&dir.join("components.json"))?,
            &text(&dir.join("THIRD-PARTY-NOTICES.txt"))?,
        )
    }
    fn parse(data: &str, notices: &str) -> Result<Self> {
        let index: Index = serde_json::from_str(data).map_err(|_| BAD)?;
        if index.format != "orange-components/1"
            || index.release != env!("CARGO_PKG_VERSION")
            || (index.profile.as_str(), index.target.as_str()) != target()
            || index.notices_sha256 != hash(notices)
            || !(1..=2000).contains(&index.components.len())
            || index.characters.len() != 4
        {
            return Err(BAD);
        }
        let mut bodies = BTreeMap::new();
        for entry in notices.split("\n=== SHA-256 ").skip(1) {
            let (id, body) = entry.split_once(" ===\n").ok_or(BAD)?;
            let body = body.strip_suffix('\n').ok_or(BAD)?;
            if hash(body) != id || bodies.insert(id.to_owned(), body.to_owned()).is_some() {
                return Err(BAD);
            }
        }
        for c in &index.components {
            if c.name.is_empty()
                || c.version.is_empty()
                || c.license.is_empty()
                || c.notices.is_empty()
                || c.notices.values().any(|key| !bodies.contains_key(key))
            {
                return Err(BAD);
            }
        }
        for id in ["orange-duck", "copper-fox", "studio-fox", "seed-san"] {
            if !index.characters.iter().any(|a| {
                a.id == id && !a.attribution.trim().is_empty() && notices.contains(&a.attribution)
            }) {
                return Err(BAD);
            }
        }
        Ok(Self { index, bodies })
    }
}

pub(crate) fn check() -> Result<()> {
    Catalog::load().map(|_| ())
}

#[derive(Default)]
pub(crate) struct Panel {
    open: bool,
    waiting: Option<mpsc::Receiver<Result<Catalog>>>,
    catalog: Option<Result<Catalog>>,
    filter: String,
    selection: Option<usize>,
}

impl Panel {
    pub fn visible(&self) -> bool {
        self.open
    }
    pub fn button(&mut self, ui: &mut egui::Ui) {
        if ui.button("关于与许可").clicked() {
            self.open = true;
            if self.waiting.is_none() && !matches!(self.catalog, Some(Ok(_))) {
                self.catalog = None;
                let (tx, rx) = mpsc::channel();
                self.waiting = Some(rx);
                let ctx = ui.ctx().clone();
                std::thread::spawn(move || {
                    let _ = tx.send(Catalog::load());
                    ctx.request_repaint();
                });
            }
        }
    }
    pub fn show(&mut self, ctx: &egui::Context) {
        if !self.visible() {
            return;
        }
        if let Some(rx) = &self.waiting {
            match rx.try_recv() {
                Ok(result) => {
                    self.catalog = Some(result);
                    self.waiting = None;
                }
                Err(mpsc::TryRecvError::Disconnected) => {
                    self.catalog = Some(Err(BAD));
                    self.waiting = None;
                }
                Err(mpsc::TryRecvError::Empty) => {}
            }
        }
        egui::Window::new("关于与许可")
            .open(&mut self.open)
            .default_width(600.)
            .vscroll(true)
            .show(ctx, |ui| {
                ui.heading(concat!("Orange Streaming · ", env!("CARGO_PKG_VERSION")));
                ui.weak("通用直播工作台 · 本机发行资料");
                let Some(result) = &self.catalog else {
                    ui.spinner();
                    return;
                };
                let cat = match result {
                    Ok(c) => c,
                    Err(e) => {
                        ui.label(*e);
                        return;
                    }
                };
                ui.label(format!(
                    "{} · {} 个依赖，含构建工具",
                    cat.index.target,
                    cat.index.components.len()
                ));
                ui.separator();
                for a in &cat.index.characters {
                    ui.label(format!("{} · {}", a.id, a.attribution));
                }
                ui.separator();
                if ui
                    .add(
                        egui::TextEdit::singleline(&mut self.filter)
                            .hint_text("按组件名、版本或许可筛选"),
                    )
                    .changed()
                {
                    self.selection = None;
                }
                let query = self.filter.trim().to_lowercase();
                egui::ScrollArea::vertical()
                    .id_salt("package-index")
                    .max_height(180.)
                    .show(ui, |ui| {
                        let mut any = false;
                        for (i, c) in cat.index.components.iter().enumerate() {
                            let title = format!("{} {} · {}", c.name, c.version, c.license);
                            if !query.is_empty() && !title.to_lowercase().contains(&query) {
                                continue;
                            }
                            any = true;
                            if ui
                                .selectable_label(self.selection == Some(i), title)
                                .clicked()
                            {
                                self.selection = Some(i);
                            }
                        }
                        if !any {
                            ui.weak("没有符合条件的组件");
                        }
                    });
                if let Some(i) = self.selection {
                    let c = &cat.index.components[i];
                    ui.strong(format!("{} {}", c.name, c.version));
                    if let Some(version) = &c.bundled_sqlite {
                        ui.label(format!("SQLite {version}"));
                    }
                    if !c.review.is_empty() {
                        ui.weak("含上游说明或标准参考文本，分发条件需单独复核。");
                    }
                    for (file, id) in &c.notices {
                        egui::CollapsingHeader::new(file)
                            .id_salt((i, file))
                            .show(ui, |ui| {
                                ui.add(egui::Label::new(&cat.bodies[id]).wrap().selectable(true));
                            });
                    }
                } else {
                    ui.weak("选中组件后展开相应文件。字体声明收录在 epaint_default_fonts 下。");
                }
            });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    #[test]
    #[ignore = "requires a matching unpacked release in ORANGE_TEST_COMPONENT_DIR"]
    fn installed_credits_allow_filtering_and_opening_notices() {
        let dir = PathBuf::from(std::env::var_os("ORANGE_TEST_COMPONENT_DIR").unwrap());
        let index = text(&dir.join("components.json")).unwrap();
        let body = text(&dir.join("THIRD-PARTY-NOTICES.txt")).unwrap();
        let catalog = Catalog::parse(&index, &body).unwrap();
        let mut panel = Panel {
            open: true,
            catalog: Some(Ok(catalog)),
            filter: "epaint_default_fonts".into(),
            ..Default::default()
        };
        let ctx = egui::Context::default();
        let mut frame = |events| {
            ctx.run(
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(1400., 1500.),
                    )),
                    events,
                    ..Default::default()
                },
                |ctx| panel.show(ctx),
            )
            .shapes
            .into_iter()
            .filter_map(|item| match item.shape {
                egui::Shape::Text(t) => {
                    Some((t.galley.job.text.clone(), t.visual_bounding_rect().center()))
                }
                _ => None,
            })
            .collect::<Vec<_>>()
        };
        frame(vec![]);
        let labels = frame(vec![]);
        assert!(labels.iter().any(|(s, _)| s.contains("VirtualCast")));
        assert!(
            !labels
                .iter()
                .any(|(s, _)| s.starts_with("orange-dialogue ") || s.starts_with("tiny-skia "))
        );
        let button = |pos, pressed| {
            vec![
                egui::Event::PointerMoved(pos),
                egui::Event::PointerButton {
                    pos,
                    button: egui::PointerButton::Primary,
                    pressed,
                    modifiers: Default::default(),
                },
            ]
        };
        let select = labels
            .iter()
            .find(|(s, _)| s.starts_with("epaint_default_fonts "))
            .unwrap()
            .1;
        frame(button(select, true));
        frame(button(select, false));
        let labels = frame(vec![]);
        let credit = labels
            .iter()
            .find(|(s, _)| s == "fonts/Hack-Regular.txt")
            .unwrap()
            .1;
        frame(button(credit, true));
        frame(button(credit, false));
        let visible = frame(vec![]);
        assert!(
            visible
                .iter()
                .any(|(s, _)| s.contains("Source Foundry Authors"))
        );
    }

    #[test]
    fn rejects_modified_wrong_release_and_unresolved_references() {
        let id = hash("license text");
        let body = format!("credits\n=== SHA-256 {id} ===\nlicense text\n");
        let assets = ["orange-duck", "copper-fox", "studio-fox", "seed-san"]
            .map(|id| json!({"id":id,"attribution":"credits"}));
        let mut item = json!({"format":"orange-components/1","release":env!("CARGO_PKG_VERSION"),
            "target":target().1,"profile":target().0,"characters":assets,"notices_sha256":hash(&body),
            "components":[{"name":"one","version":"1.0","license":"MIT","notices":{"LICENSE":id},"review":[]}]});
        assert!(Catalog::parse(&item.to_string(), &body).is_ok());
        assert!(
            Catalog::parse(&item.to_string(), &body.replace("license text", "changed")).is_err()
        );
        item["release"] = json!("old");
        assert!(Catalog::parse(&item.to_string(), &body).is_err());
        item["release"] = json!(env!("CARGO_PKG_VERSION"));
        item["components"][0]["notices"]["LICENSE"] = json!("missing");
        assert!(Catalog::parse(&item.to_string(), &body).is_err());
    }
}
