//! Static scene previews share the same placeholders and never carry
//! camera, window or display bindings to a render thread.
use orange_program::scene::{Input, Scene};

#[derive(Default)]
pub(crate) struct Layout {
    pub placeholders: bool,
    pub has_video: bool,
}
impl Layout {
    pub fn prepare(&mut self, scene: &mut Scene, posters: bool) {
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
                        self.has_video = true;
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
            self.placeholders = true;
        }
    }
}
