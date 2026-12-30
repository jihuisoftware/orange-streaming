//! Explicit operator files. No automatic persistence and no path or launch
//! settings in the portable format. Each link refers to a saved layout.
use super::{Panel, Scene, Section, reader, sections};
use crate::production::playlist::preset::digest;
use orange_program::scene::MAX_SCENES;
use serde::{Deserialize, Serialize};
use std::{
    collections::HashSet,
    fs::File,
    io::{Read, Write},
    path::Path,
};

const MAX_BYTES: u64 = 256 * 1024;
pub(super) const EXT: &str = "orange-prompt";
const BAD: &str = "提词稿格式或参数无效，请检查文件。";
const CHANGED: &str = "已保存场景与稿件不匹配。请重新核对，或仅载入文字。";
type Result<T> = std::result::Result<T, &'static str>;

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Link {
    section: usize,
    scene_id: u32,
    scene_sha256: String,
}
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Book {
    version: u8,
    text: String,
    font_size: u32,
    lines_per_minute: u32,
    links: Vec<Link>,
}

fn validate_text(text: &str) -> Result<Vec<Section>> {
    if text
        .chars()
        .any(|ch| ch.is_control() && !matches!(ch, '\n' | '\r' | '\t'))
    {
        return Err("请移除稿件中的控制字符。");
    }
    sections(text)
}

fn fingerprint(scenes: &[Scene], id: u32) -> Result<String> {
    let scene = scenes.iter().find(|s| s.id == id).ok_or(CHANGED)?;
    digest(scene)
}

impl Book {
    fn validate(&self) -> Result<usize> {
        if self.version != 1
            || !reader::FONT.contains(&self.font_size)
            || !reader::RATE.contains(&self.lines_per_minute)
            || self.links.len() > MAX_SCENES
        {
            return Err(BAD);
        }
        let count = validate_text(&self.text)?.len();
        let mut used = HashSet::new();
        let mut linked = HashSet::new();
        for link in &self.links {
            if !(1..=count).contains(&link.section)
                || link.scene_id == 0
                || !used.insert(link.scene_id)
                || !linked.insert(link.section)
                || link.scene_sha256.len() != 64
                || !link
                    .scene_sha256
                    .bytes()
                    .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
            {
                return Err(BAD);
            }
        }
        Ok(count)
    }
}

pub(super) fn encode(panel: &Panel, scenes: &[Scene], plain: bool) -> Result<Vec<u8>> {
    validate_text(&panel.draft)?;
    if plain {
        return Ok(panel.draft.as_bytes().to_vec());
    }
    let mut links = Vec::new();
    for (index, part) in panel.sections.iter().enumerate() {
        if let Some(id) = part.scene {
            links.push(Link {
                section: index + 1,
                scene_id: id,
                scene_sha256: fingerprint(scenes, id)
                    .map_err(|_| "关联场景已移除，请先解除关联或另存 TXT。")?,
            });
        }
    }
    let book = Book {
        version: 1,
        text: panel.draft.clone(),
        font_size: panel.scroll.size,
        lines_per_minute: panel.scroll.rate,
        links,
    };
    book.validate()?;
    serde_json::to_vec_pretty(&book).map_err(|_| BAD)
}

pub(super) fn save(path: &Path, data: &[u8], plain: bool) -> Result<()> {
    let ext = if plain { "txt" } else { EXT };
    let mut path = path.to_path_buf();
    if path.extension().is_none() {
        path.set_extension(ext);
    }
    if !path
        .extension()
        .is_some_and(|v| v.eq_ignore_ascii_case(ext))
    {
        return Err("请使用与保存格式匹配的新文件名。");
    }
    if data.is_empty() || data.len() as u64 > MAX_BYTES {
        return Err(BAD);
    }
    let mut temp = tempfile::NamedTempFile::new_in(path.parent().ok_or("请选择提词稿目录。")?)
        .map_err(|_| "无法创建提词稿临时文件。")?;
    temp.write_all(data)
        .and_then(|_| temp.as_file().sync_all())
        .map_err(|_| "无法完整写入提词稿，请检查磁盘空间。")?;
    temp.persist_noclobber(path)
        .map_err(|_| "未能保存，请选择未占用的新文件名。")?;
    Ok(())
}

pub(super) struct Import {
    book: Book,
    pub count: usize,
    pub plain: bool,
}
impl Import {
    pub fn read(path: &Path) -> Result<Self> {
        let plain = match path.extension().and_then(|x| x.to_str()) {
            Some(v) if v.eq_ignore_ascii_case("txt") => true,
            Some(v) if v.eq_ignore_ascii_case(EXT) => false,
            _ => return Err("请选择 .orange-prompt 或 UTF-8 .txt 文件。"),
        };
        if !crate::profile::exists(path, false).unwrap_or(false) {
            return Err("请选择普通提词稿文件。");
        }
        let mut bytes = Vec::new();
        File::open(path)
            .and_then(|f| f.take(MAX_BYTES + 1).read_to_end(&mut bytes))
            .map_err(|_| "读取提词稿失败。")?;
        Self::parse(&bytes, plain)
    }
    pub fn parse(bytes: &[u8], plain: bool) -> Result<Self> {
        if bytes.len() as u64 > MAX_BYTES {
            return Err("提词稿文件超过 256 KiB。");
        }
        let bytes = bytes.strip_prefix(b"\xef\xbb\xbf").unwrap_or(bytes);
        let book: Book = if plain {
            let text = std::str::from_utf8(bytes).map_err(|_| "请将纯文本另存为 UTF-8。")?;
            Book {
                version: 1,
                text: text.replace("\r\n", "\n").replace('\r', "\n"),
                font_size: reader::Scroll::default().size,
                lines_per_minute: reader::Scroll::default().rate,
                links: Vec::new(),
            }
        } else {
            serde_json::from_slice(bytes).map_err(|_| BAD)?
        };
        let count = book.validate()?;
        Ok(Self { book, count, plain })
    }
    pub fn text(&self) -> &str {
        &self.book.text
    }
    pub fn settings(&self) -> (u32, u32) {
        (self.book.font_size, self.book.lines_per_minute)
    }
    pub fn check(&self, scenes: &[Scene]) -> Vec<(usize, u32, bool)> {
        self.book
            .links
            .iter()
            .map(|v| {
                (
                    v.section,
                    v.scene_id,
                    fingerprint(scenes, v.scene_id).is_ok_and(|d| d == v.scene_sha256),
                )
            })
            .collect()
    }

    pub fn install(&self, panel: &mut Panel, scenes: &[Scene], text_only: bool) -> Result<()> {
        let mut parts = validate_text(self.text())?;
        if !text_only && !self.plain {
            // The editor may have changed while the operator inspected
            // the preview. Resolve every link again before mutating anything.
            for (section, id, valid) in self.check(scenes) {
                if !valid {
                    return Err(CHANGED);
                }
                parts[section - 1].scene = Some(id);
            }
            (panel.scroll.size, panel.scroll.rate) = self.settings();
        }
        panel.changed();
        panel.generation = panel.generation.wrapping_add(1);
        panel.draft = self.book.text.clone();
        panel.sections = parts;
        panel.reading = false;
        Ok(())
    }
}
