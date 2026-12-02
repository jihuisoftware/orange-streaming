use crate::{LIMIT, Manifest, Pack, Renderer, Result, parse, safe_path};
use std::{
    collections::{BTreeMap, BTreeSet},
    io::Write,
};

// The on-wire bytes are also the input to Pack::digest. There is no archive decompression.
pub const BUNDLE_LIMIT: usize = LIMIT + 65536 + 64 * (4096 + 16) + 8;
impl Manifest {
    pub(super) fn files(&self) -> Result<Vec<&String>> {
        match &self.renderer {
            Renderer::Gltf3d { file, .. } | Renderer::Vrm1 { file, .. } => Ok(vec![file]),
            Renderer::Layers { layers } if layers.len() <= 64 => {
                Ok(layers.iter().map(|v| &v.file).collect())
            }
            _ => Err("角色包图层数超限".into()),
        }
    }
    pub fn format(&self) -> &'static str {
        match self.renderer {
            Renderer::Layers { .. } => "layers",
            Renderer::Gltf3d { .. } => "glb",
            Renderer::Vrm1 { .. } => "vrm1",
        }
    }
}
fn field<'a>(src: &mut &'a [u8], limit: usize) -> Result<&'a [u8]> {
    let (size, tail) = src.split_at_checked(8).ok_or("角色包字段不完整")?;
    let size = usize::try_from(u64::from_le_bytes(size.try_into()?))?;
    if size > limit {
        return Err("角色包字段超出大小预算".into());
    }
    let (value, rest) = tail.split_at_checked(size).ok_or("角色包数据不完整")?;
    *src = rest;
    Ok(value)
}
fn portable(name: &str) -> bool {
    safe_path(name)
        && name.len() <= 4096
        && !name
            .split('/')
            .next()
            .is_some_and(|s| s.eq_ignore_ascii_case("character.json"))
        && name.split('/').all(|part| {
            let first = part
                .split('.')
                .next()
                .unwrap_or("")
                .trim_end()
                .to_ascii_uppercase();
            let device = matches!(
                first.as_str(),
                "CON" | "PRN" | "AUX" | "NUL" | "CONIN$" | "CONOUT$"
            ) || ["COM", "LPT"].iter().any(|p| {
                first.strip_prefix(p).is_some_and(|n| {
                    matches!(
                        n,
                        "1" | "2" | "3" | "4" | "5" | "6" | "7" | "8" | "9" | "¹" | "²" | "³"
                    )
                })
            });
            !device
                && !part.ends_with([' ', '.'])
                && !part
                    .chars()
                    .any(|c| c.is_control() || matches!(c, '<' | '>' | '"' | '|' | '?' | '*'))
        })
}
impl Pack {
    pub fn write_bundle(&self, out: &mut impl Write) -> std::io::Result<()> {
        let mut add = |data: &[u8]| {
            out.write_all(&(data.len() as u64).to_le_bytes())?;
            out.write_all(data)
        };
        add(&self.manifest)?;
        for (name, data) in &self.files {
            add(name.as_bytes())?;
            add(data)?;
        }
        Ok(())
    }
    pub fn from_bundle(mut bytes: &[u8]) -> Result<Self> {
        if bytes.len() > BUNDLE_LIMIT {
            return Err("角色包超出大小预算".into());
        }
        let manifest = field(&mut bytes, 65536)?.to_vec();
        let description = parse(&manifest)?;
        let expected: BTreeSet<_> = description
            .files()?
            .into_iter()
            .map(String::as_str)
            .collect();
        let mut files = BTreeMap::new();
        let mut left = LIMIT;
        let mut folded = BTreeSet::new();
        for expected in expected {
            let name = std::str::from_utf8(field(&mut bytes, 4096)?)?;
            if name != expected || !portable(name) || !folded.insert(name.to_lowercase()) {
                return Err("角色包文件列表与清单不符或文件名不兼容".into());
            }
            let data = field(&mut bytes, left)?;
            left -= data.len();
            files.insert(name.into(), data.to_vec());
        }
        if !bytes.is_empty() {
            return Err("角色包包含未声明的附加数据".into());
        }
        // Windows cannot materialize a path as both a file and a parent directory.
        for name in &folded {
            for (i, _) in name.match_indices('/') {
                if folded.contains(&name[..i]) {
                    return Err("角色包路径冲突".into());
                }
            }
        }
        Ok(Self { manifest, files })
    }
}
