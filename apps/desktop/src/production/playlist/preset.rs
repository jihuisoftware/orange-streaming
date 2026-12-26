//! Standalone order file. No room, capture identities, paths, scene names
//! or output credentials are persisted. A file never starts a programme.
use super::*;
use sha2::{Digest, Sha256};
use std::{
    fs::File,
    io::{Read, Write},
    path::Path,
};

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Preset {
    version: u8,
    rounds: u32,
    items: Vec<Reference>,
}
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Reference {
    entry: Entry,
    scene_sha256: String,
}

fn digest(scene: &Scene) -> Result<String, &'static str> {
    // Scene serialization deliberately omits bound device targets.
    let data = serde_json::to_vec(scene).map_err(|_| "场景内容无效")?;
    Ok(format!("{:x}", Sha256::digest(&data)))
}

impl Panel {
    pub(super) fn save(&self, path: &Path, scenes: &[Scene]) -> Result<(), &'static str> {
        self.check()?;
        let mut items = Vec::new();
        for &entry in &self.entries {
            items.push(Reference {
                entry,
                scene_sha256: digest(entry.scene(scenes)?)?,
            });
        }
        let data = serde_json::to_vec_pretty(&Preset {
            version: 1,
            rounds: self.rounds,
            items,
        })
        .map_err(|_| "无法导出轮播设置")?;
        let mut file = File::create_new(path).map_err(|_| "创建失败，请换用未占用的新文件名")?;
        file.write_all(&data)
            .and_then(|_| file.sync_all())
            .map_err(|_| "文件未完整写入，请重新导出")
    }
    pub(super) fn load(&mut self, path: &Path, scenes: &[Scene]) -> Result<(), &'static str> {
        const MAX: u64 = 128 * 1024;
        let mut raw = Vec::new();
        File::open(path)
            .map_err(|_| "无法打开轮播设置")?
            .take(MAX + 1)
            .read_to_end(&mut raw)
            .map_err(|_| "无法读取轮播设置")?;
        if raw.len() as u64 > MAX {
            return Err("轮播设置文件过大");
        }
        let preset: Preset = serde_json::from_slice(&raw).map_err(|_| "无法识别轮播设置文件")?;
        if preset.version != 1
            || preset.rounds > MAX_ROUNDS
            || !(1..=MAX_SCENES).contains(&preset.items.len())
        {
            return Err("轮播设置的版本、数量或轮数无效");
        }
        let mut entries = Vec::new();
        for r in preset.items {
            if digest(r.entry.scene(scenes)?)? != r.scene_sha256 {
                return Err("房间中的场景与文件不一致，请核对房间和场景版本");
            }
            entries.push(r.entry);
        }
        self.entries = entries;
        self.rounds = preset.rounds;
        self.clear_review();
        Ok(())
    }
    pub(super) fn files(&mut self, ui: &mut egui::Ui, scenes: &[Scene]) {
        let dialog = || rfd::FileDialog::new().add_filter("场景轮播", &["orange-playlist"]);
        ui.horizontal_wrapped(|ui| {
            if ui
                .add_enabled(!self.entries.is_empty(), egui::Button::new("导出轮播设置…"))
                .clicked()
                && let Some(path) = dialog()
                    .set_file_name("场景轮播.orange-playlist")
                    .save_file()
            {
                self.note = self
                    .save(&path, scenes)
                    .err()
                    .unwrap_or("已导出轮播设置，不含素材和设备授权。")
                    .into();
            }
            if ui.button("载入轮播设置…").clicked()
                && let Some(path) = dialog().pick_file()
            {
                self.note = self
                    .load(&path, scenes)
                    .err()
                    .unwrap_or("已载入，请核对场景与采集来源。")
                    .into();
            }
        });
        ui.weak("设置只适用于内容匹配的房间。载入成功后替换当前列表，仍要单独确认开播和轮播。");
    }
}
