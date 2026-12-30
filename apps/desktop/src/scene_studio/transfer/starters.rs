//! Self-contained local rooms. Re-open the same trusted source when the
//! operator confirms, then use the ordinary room validation and commit path.
use super::*;
use orange_program::{
    canvas::Canvas,
    scene::{Compositor, Scene},
};

mod product;
#[cfg(test)]
mod tests;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Example {
    Street,
    Product,
    Zoom,
}

impl Example {
    pub(super) const ALL: [Self; 3] = [Self::Street, Self::Product, Self::Zoom];
    pub(super) fn label(self) -> &'static str {
        match self {
            Self::Street => "宠物街 · 午后散步",
            Self::Product => "商品讲解 · 雾青水杯",
            Self::Zoom => "转场练习 · 角落缩放",
        }
    }
    pub(super) fn description(self) -> &'static str {
        match self {
            Self::Street => {
                "四个静态街景、随场信息卡和待审核资料。可配合提词器的「宠物街四站导览」，或排练模拟投票。"
            }
            Self::Product => {
                "三幅可编辑的商品示例、随场信息卡、讲稿和待审核资料。水杯为虚构样品，正式开播前请替换内容。"
            }
            Self::Zoom => {
                "全屏和画中画测试信号，五项轮播演示左下、右下放大与缩回。可先在「转场预演」中查看。"
            }
        }
    }
    fn open(self) -> Result<(Box<dyn Read>, u64)> {
        let header = match self {
            Self::Street => {
                let bytes =
                    &include_bytes!("../../../../../assets/templates/PetStreet.orange-room")[..];
                return Ok((Box::new(bytes), bytes.len() as u64));
            }
            Self::Product => product::build()?,
            Self::Zoom => Header {
                title: self.label().into(),
                video: Profile::default(),
                deck: Deck::default(),
                presenter: Plan::default(),
                actors: Default::default(),
                cards: None,
                playlist: Some(Preset::parse(include_bytes!(
                    "../../../../../assets/templates/ZoomTour.orange-playlist"
                ))?),
            },
        };
        // The two generated examples contain no external assets.
        let mut bytes = Vec::new();
        header.write(&mut bytes)?;
        let len = bytes.len() as u64;
        Ok((Box::new(io::Cursor::new(bytes)), len))
    }
}

pub(super) enum Package {
    File(PathBuf),
    Example(Example),
}
impl Package {
    pub(super) fn open(&self) -> Result<(Box<dyn Read>, u64)> {
        match self {
            Self::File(path) => {
                if !crate::profile::exists(path, false)? {
                    return Err("房间包不存在".into());
                }
                let file = fs::File::open(path)?;
                let size = file.metadata()?.len();
                Ok((Box::new(BufReader::new(file)), size))
            }
            Self::Example(example) => example.open(),
        }
    }
    pub(super) fn read(&self, input: &mut impl Read) -> Result<Header> {
        let mut header = Header::read(input)?;
        if let Self::Example(example) = self {
            if *example == Example::Street {
                header.presenter.sheet.materials.import_csv(include_bytes!(
                    "../../../../../assets/templates/PetStreet.csv"
                ))?;
            }
            // This gallery must stay safe to preview offline, even if
            // someone later replaces a template in the source tree.
            if header.title != example.label()
                || !header.actors.is_empty()
                || header.presenter.preferred_actor.is_some()
                || !header.presenter.sheet.presenters.is_empty()
                || header
                    .presenter
                    .sheet
                    .materials
                    .cards
                    .iter()
                    .any(|c| c.approved)
                || header.deck.scenes.iter().any(|s| {
                    s.tone
                        || s.layers.iter().any(|l| {
                            !matches!(
                                l.input,
                                Input::Solid { .. }
                                    | Input::Text { .. }
                                    | Input::Image { .. }
                                    | Input::Pattern
                            )
                        })
                })
            {
                return Err("示例内容不符合离线预览要求。".into());
            }
            header.validate()?;
        }
        Ok(header)
    }
}

struct Pair {
    name: String,
    pictures: [egui::ColorImage; 2],
}
pub(super) struct Preview {
    example: Example,
    pairs: Vec<Pair>,
    index: usize,
    textures: Option<[egui::TextureHandle; 2]>,
}
impl Preview {
    pub(super) fn load(root: &Path, example: Example, stop: &AtomicBool) -> Result<Incoming> {
        let package = Package::Example(example);
        let (file, size) = package.open()?;
        let mut input = Stream(file, stop);
        let header = package.read(&mut input)?;
        let name = rooms::Catalog::read(root)?.unused_name(&header.title);
        // Preview never publishes assets into the real room library.
        let dir = tempfile::tempdir()?;
        let store = ImageStore::new(dir.path());
        store.read_deck_assets(&header.deck, &mut input)?;
        let mut pairs = Vec::new();
        for scene in &header.deck.scenes {
            input.check()?;
            let pictures = store.load(scene)?;
            let draw = |canvas| -> Result<egui::ColorImage> {
                input.check()?;
                let mut comp = Compositor::with_pictures(scene, canvas, true, &pictures)?;
                let size = comp.size();
                let mut bytes = vec![0; size[0] * size[1] * 4];
                comp.render(0, &mut bytes);
                Ok(egui::ColorImage::from_rgba_unmultiplied(size, &bytes))
            };
            pairs.push(Pair {
                name: scene.name.clone(),
                pictures: [draw(Canvas::Landscape)?, draw(Canvas::Portrait)?],
            });
        }
        input.check()?;
        Ok(Incoming {
            package,
            size,
            header,
            name,
            preview: Some(Self {
                example,
                pairs,
                index: 0,
                textures: None,
            }),
        })
    }

    pub(super) fn show(&mut self, ui: &mut egui::Ui) {
        ui.label(self.example.description());
        let old = self.index;
        ui.horizontal_wrapped(|ui| {
            for (i, pair) in self.pairs.iter().enumerate() {
                ui.selectable_value(&mut self.index, i, &pair.name);
            }
        });
        if old != self.index {
            self.textures = None;
        }
        let textures = self.textures.get_or_insert_with(|| {
            self.pairs[self.index].pictures.clone().map(|image| {
                ui.ctx()
                    .load_texture("room-example", image, egui::TextureOptions::LINEAR)
            })
        });
        let width = (ui.available_width() - ui.spacing().item_spacing.x).max(1.);
        let height = (width / (16. / 9. + 9. / 16.)).min(180.);
        ui.horizontal(|ui| {
            for tex in textures {
                let size = tex.size_vec2();
                ui.image((tex.id(), size * (height / size.y)));
            }
        });
        ui.weak("横屏与竖屏静态预览 · 信息卡需另行确认轮播后显示。");
    }
}
