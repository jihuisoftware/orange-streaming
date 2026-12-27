//! Build saved layouts on a background thread. Replace live inputs before
//! handing work off. An optional video poster opens only the verified local
//! video track. There are no device handles, audio routes or output connections.
use super::Source;
#[cfg(test)]
mod tests;
use eframe::egui;
use orange_program::{
    canvas::Canvas,
    scene::{
        Compositor, Deck, ImageStore, Input, Pictures, Scene,
        transition::{Effect, Transition},
    },
    video::{Rate, Resolution},
};
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
    mpsc,
};

type Load<T> = Result<T, &'static str>;
#[derive(Clone, PartialEq, Eq)]
pub(super) struct Pair {
    scenes: [Scene; 2],
    resolution: Resolution,
    pub placeholders: bool,
    pub has_video: bool,
}

impl Pair {
    pub fn select(
        deck: &Deck,
        ids: [Source; 2],
        resolution: Resolution,
        posters: bool,
    ) -> Load<Self> {
        let mut placeholders = false;
        let mut has_video = false;
        let mut layout = |i: usize| -> Load<Scene> {
            let mut scene = match ids[i] {
                Source::Full => Deck::default().scenes.remove(0),
                Source::Inset => Deck::default().scenes.remove(1),
                Source::Saved(id) => deck
                    .scenes
                    .iter()
                    .find(|s| s.id == id)
                    .ok_or("场景已删除，请重新选择")?
                    .clone(),
            };
            scene.tone = false;
            scene
                .layers
                .retain(|l| !matches!(&l.input,Input::Media{clip} if !clip.file.format.video()));
            for layer in &mut scene.layers {
                let rgb = match layer.input {
                    Input::Capture { .. } => [40, 91, 150],
                    Input::Avatar { .. } => [182, 89, 31],
                    Input::Media { ref mut clip } => {
                        if [layer.landscape, layer.portrait]
                            .iter()
                            .any(|l| l.visible && l.opacity > 0)
                        {
                            has_video = true;
                            if posters {
                                continue;
                            }
                        } else if posters && !layer.masks.is_empty() {
                            // A hidden view can still supply exclusions to a
                            // visible copy. Keep its identity, not its decoder.
                            clip.subtitles = None;
                            continue;
                        }
                        [21, 122, 111]
                    }
                    _ => continue,
                };
                layer.input = Input::Solid { rgb };
                layer.masks.clear();
                layer.video_delay_ms = 0;
                placeholders = true;
            }
            Ok(scene)
        };
        Ok(Self {
            scenes: [layout(0)?, layout(1)?],
            resolution,
            placeholders,
            has_video,
        })
    }

    fn build(&self, store: Load<ImageStore>, stop: &AtomicBool) -> Load<Frames> {
        let mut posters = std::collections::BTreeMap::<_, Arc<image::RgbaImage>>::new();
        let mut draw = |scene: &Scene| -> Load<[Image; 2]> {
            if stop.load(Ordering::Acquire) {
                return Err("已取消预演");
            }
            let mut video = orange_program::scene::capture::Frames::new();
            for layer in &scene.layers {
                let Input::Media { clip } = &layer.input else {
                    continue;
                };
                if ![layer.landscape, layer.portrait]
                    .iter()
                    .any(|l| l.visible && l.opacity > 0)
                {
                    continue;
                }
                let id = layer.id;
                if stop.load(Ordering::Acquire) {
                    return Err("已取消预演");
                }
                let image = match posters.entry((clip.file.clone(), clip.trim)) {
                    std::collections::btree_map::Entry::Occupied(e) => e.get().clone(),
                    std::collections::btree_map::Entry::Vacant(e) => {
                        let bytes = orange_capture::player::clip_poster(
                            store.as_ref().map_err(|s| *s)?,
                            clip,
                        )?;
                        e.insert(bytes).clone()
                    }
                };
                video.insert(id, image);
            }
            let pictures = if scene.needs_pictures() {
                store.as_ref().map_err(|s| *s)?.load(scene)?
            } else {
                Pictures::default()
            };
            let render = |canvas| -> Load<Image> {
                let mut c =
                    Compositor::at_resolution(scene, canvas, true, &pictures, self.resolution)?;
                let size = c.size();
                let mut pixels = vec![0; size[0] * size[1] * 4];
                c.render_media(0, &mut pixels, &video, |id| {
                    scene.clips().find(|(layer, _)| *layer == id).map_or(
                        (None, 10_000),
                        |(_, clip)| {
                            (
                                Some(clip.trim.start()),
                                clip.fades.video.opacity(0, u64::MAX),
                            )
                        },
                    )
                });
                Ok(Image { size, pixels })
            };
            Ok([render(Canvas::Landscape)?, render(Canvas::Portrait)?])
        };
        // Decoded full-size assets for the first scene are released before
        // loading the second. Only the four small layout previews survive.
        let [a, b] = draw(&self.scenes[0])?;
        let [c, d] = draw(&self.scenes[1])?;
        Ok(Frames {
            canvases: [CanvasPair::new(a, c), CanvasPair::new(b, d)],
            last: None,
        })
    }
}

struct Image {
    size: [usize; 2],
    pixels: Vec<u8>,
}
struct CanvasPair {
    old: Image,
    next: Image,
    mixed: Vec<u8>,
    texture: Option<egui::TextureHandle>,
}

impl CanvasPair {
    fn new(old: Image, next: Image) -> Self {
        debug_assert_eq!(old.size, next.size);
        Self {
            mixed: vec![0; next.pixels.len()],
            old,
            next,
            texture: None,
        }
    }
    fn render(&mut self, spec: Transition, frame: u64, rate: Rate) {
        if frame == 0 {
            self.mixed.copy_from_slice(&self.old.pixels);
        } else {
            self.mixed.copy_from_slice(&self.next.pixels);
            if spec.effect != Effect::Cut {
                spec.paint_at(
                    frame * rate.samples() as u64,
                    self.old.size[0],
                    &self.old.pixels,
                    &mut self.mixed,
                    rate,
                );
            }
        }
    }
    fn upload(&mut self, ctx: &egui::Context) {
        let frame = egui::ColorImage::from_rgba_unmultiplied(self.old.size, &self.mixed);
        match &mut self.texture {
            Some(t) => t.set(frame, egui::TextureOptions::LINEAR),
            None => {
                self.texture = Some(ctx.load_texture(
                    "transition-rehearsal",
                    frame,
                    egui::TextureOptions::LINEAR,
                ))
            }
        }
    }
}

pub(super) struct Frames {
    canvases: [CanvasPair; 2],
    last: Option<(Transition, u64, Rate)>,
}
impl Frames {
    pub fn show(&mut self, ui: &mut egui::Ui, spec: Transition, frame: u64, rate: Rate) {
        if self.last != Some((spec, frame, rate)) {
            for pair in &mut self.canvases {
                pair.render(spec, frame, rate);
                pair.upload(ui.ctx());
            }
            self.last = Some((spec, frame, rate));
        }
        let width = (ui.available_width() - ui.spacing().item_spacing.x).clamp(1., 780.);
        let aspect = 16. / 9.;
        let h = width / (aspect + 1. / aspect);
        ui.horizontal(|ui| {
            for (pair, ratio) in self.canvases.iter().zip([aspect, 1. / aspect]) {
                if let Some(t) = &pair.texture {
                    ui.add(egui::Image::new(t).fit_to_exact_size(egui::vec2(h * ratio, h)));
                }
            }
        });
    }
}

struct Pending {
    key: Pair,
    rx: mpsc::Receiver<Load<Frames>>,
    stop: Arc<AtomicBool>,
}
impl Drop for Pending {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Release);
    }
}
#[derive(Default)]
pub(super) struct Loader {
    pending: Option<Pending>,
    ready: Option<(Pair, Load<Frames>)>,
}
impl Loader {
    pub fn discard(&mut self) {
        self.ready = None;
        // Keep the sole in-flight slot occupied until the worker returns.
        if let Some(job) = &self.pending {
            job.stop.store(true, Ordering::Release);
            if !matches!(job.rx.try_recv(), Err(mpsc::TryRecvError::Empty)) {
                self.pending = None;
            }
        }
    }
    pub fn poll(
        &mut self,
        ctx: &egui::Context,
        pair: Pair,
        store: Load<ImageStore>,
    ) -> Option<Load<&mut Frames>> {
        if let Some(job) = &self.pending {
            if job.key != pair {
                job.stop.store(true, Ordering::Release);
            }
            let result = match job.rx.try_recv() {
                Ok(r) => r,
                Err(mpsc::TryRecvError::Disconnected) => Err("预演载入已中断"),
                Err(mpsc::TryRecvError::Empty) => return None,
            };
            if job.key == pair && !job.stop.load(Ordering::Acquire) {
                self.ready = Some((job.key.clone(), result));
            }
            self.pending = None;
        }
        if self.ready.as_ref().is_some_and(|(key, _)| *key == pair) {
            return self.ready.as_mut().map(|(_, v)| v.as_mut().map_err(|s| *s));
        }
        self.ready = None;
        let job = pair.clone();
        let (tx, rx) = mpsc::channel();
        let stop = Arc::new(AtomicBool::new(false));
        self.pending = Some(Pending {
            key: pair,
            rx,
            stop: stop.clone(),
        });
        let wake = ctx.clone();
        std::thread::spawn(move || {
            let _ = tx.send(job.build(store, &stop));
            wake.request_repaint();
        });
        None
    }
}
