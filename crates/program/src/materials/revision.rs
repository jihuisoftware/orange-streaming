//! Local catalogue exchange and reviewed changes. No CSV field carries
//! approval or permission to change an independently edited programme.
use super::{Card, Catalog, Type};
use crate::rundown::{Kind, Rundown, Segment};
use sha2::{Digest, Sha256};
use std::collections::{BTreeSet, HashSet};

mod batch;
#[cfg(test)]
mod tests;
pub use batch::{Applied, Batch, Change, Choice, Decision, Row, Summary};

pub const MAX_BYTES: usize = 256 * 1024;
const COLUMNS: [&str; 6] = ["编号", "类型", "名称", "别名", "事实", "话术"];
const REVISION: &str = "原版本";
const BOM: &[u8] = b"\xef\xbb\xbf";

fn stamp(c: &Card) -> String {
    let bytes = serde_json::to_vec(c).expect("serializable catalogue entry");
    format!("v1-{:x}", Sha256::digest(bytes))
}

// Prefix formula-like cells and double a leading literal apostrophe. Apply
// this convention only to the versioned format, never to legacy CSVs.
fn protect(value: &str) -> bool {
    value.starts_with(['\'', '\t', '\r', '\n'])
        || value
            .trim_start()
            .starts_with(['=', '+', '-', '@', '＝', '＋', '－', '＠'])
}
fn encode(value: &str) -> String {
    if protect(value) {
        format!("'{value}")
    } else {
        value.to_owned()
    }
}
fn decode(value: &str) -> &str {
    value
        .strip_prefix('\'')
        .filter(|s| protect(s))
        .unwrap_or(value)
}

impl Catalog {
    /// Export all editable fields and the baseline version. Imported rows
    /// still require explicit review even when the original was approved.
    pub fn revision_csv(&self) -> Result<Vec<u8>, String> {
        self.validate()?;
        let mut writer = csv::WriterBuilder::new()
            .terminator(csv::Terminator::CRLF)
            .quote_style(csv::QuoteStyle::Always)
            .from_writer(BOM.to_vec());
        writer
            .write_record(COLUMNS.into_iter().chain([REVISION]))
            .map_err(|e| e.to_string())?;
        for c in &self.cards {
            writer
                .write_record([
                    encode(&c.code),
                    c.kind.label().to_owned(),
                    encode(&c.title),
                    encode(&c.aliases),
                    encode(&c.facts),
                    encode(&c.script),
                    stamp(c),
                ])
                .map_err(|e| e.to_string())?;
        }
        let bytes = writer.into_inner().map_err(|e| e.to_string())?;
        if bytes.len() > MAX_BYTES {
            return Err("导出资料超过 256 KiB".into());
        }
        Ok(bytes)
    }
}

// The csv reader tolerates EOF inside a quoted field. A missing end
// quote in the script column could otherwise absorb the following rows.
fn check_quotes(bytes: &[u8]) -> Result<(), String> {
    let mut field_start = true;
    let mut quoted = false;
    let mut input = bytes.iter().copied().peekable();
    while let Some(byte) = input.next() {
        if quoted {
            if byte == b'"' {
                if input.peek() == Some(&b'"') {
                    input.next();
                } else {
                    quoted = false;
                }
            }
        } else {
            if field_start && byte == b'"' {
                quoted = true;
            }
            field_start = matches!(byte, b',' | b'\r' | b'\n');
        }
    }
    if quoted {
        return Err("CSV 带引号的字段未结束，请检查导出的表格".into());
    }
    Ok(())
}

pub(super) fn read(bytes: &[u8]) -> Result<Vec<(Card, Option<String>)>, String> {
    if bytes.len() > MAX_BYTES {
        return Err("CSV 超过 256 KiB".into());
    }
    let bytes = bytes.strip_prefix(BOM).unwrap_or(bytes);
    check_quotes(bytes)?;
    let mut csv = csv::ReaderBuilder::new()
        .trim(csv::Trim::Headers)
        .from_reader(bytes);
    let headers = csv.headers().map_err(|e| e.to_string())?;
    let versioned = headers.iter().eq(COLUMNS.into_iter().chain([REVISION]));
    if !versioned && !headers.iter().eq(COLUMNS) {
        return Err("请使用资料模板的六列表头，或带「原版本」的七列更新表".into());
    }
    let mut rows = Vec::new();
    let mut codes = HashSet::new();
    for (index, row) in csv.records().enumerate() {
        let n = index + 1;
        let row = row.map_err(|e| format!("第 {n} 条资料无法读取：{e}"))?;
        if rows.len() >= Catalog::MAX {
            return Err("一次最多导入 64 条资料".into());
        }
        let col = |i: usize| {
            if versioned {
                decode(&row[i])
            } else {
                row[i].trim()
            }
        };
        let kind = match row[1].trim() {
            "商品" => Type::Product,
            "知识" => Type::Knowledge,
            _ => return Err(format!("第 {n} 条类型应为商品或知识")),
        };
        let code = col(0).trim();
        if !codes.insert(code.to_lowercase()) {
            return Err(format!("第 {n} 条与文件内其他资料编号重复：{code}"));
        }
        let baseline = match row.get(6).map(str::trim) {
            None | Some("") => None,
            Some(v)
                if v.strip_prefix("v1-")
                    .is_some_and(|s| s.len() == 64 && s.bytes().all(|b| b.is_ascii_hexdigit())) =>
            {
                Some(v.to_ascii_lowercase())
            }
            _ => return Err(format!("第 {n} 条原版本格式无效，请检查更新表")),
        };
        rows.push((
            Card {
                code: code.into(),
                kind,
                title: col(2).into(),
                aliases: col(3).into(),
                facts: col(4).into(),
                script: col(5).into(),
                approved: false,
            },
            baseline,
        ));
    }
    Catalog {
        cards: rows.iter().map(|(c, _)| c.clone()).collect(),
    }
    .validate()?;
    Ok(rows)
}

impl Card {
    pub fn segment(&self) -> Option<Segment> {
        if !self.approved || self.title.trim().is_empty() || self.script.trim().is_empty() {
            return None;
        }
        Some(Segment {
            gestures: Vec::new(),
            kind: if self.kind == Type::Product {
                Kind::Product
            } else {
                Kind::Narration
            },
            title: self.title.clone(),
            text: self.script.clone(),
        })
    }
}
