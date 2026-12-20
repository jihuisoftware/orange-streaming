//! Package-specific dependency declarations and attribution texts. Never use
//! the packaging host's default target to infer a different platform's graph.
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, BTreeSet};
use std::error::Error;
use std::fmt::Write as _;
use std::fs;
use std::path::Path;
use std::process::Command;

type Result<T> = std::result::Result<T, Box<dyn Error>>;
pub const FILES: [&str; 2] = ["THIRD-PARTY-NOTICES.txt", "components.json"];
const VERSION: &str = env!("CARGO_PKG_VERSION");
const REGISTRY: &str = "registry+https://github.com/rust-lang/crates.io-index";
const SCOPE: &str = "Cargo normal and build dependencies for the selected binaries and target, including build tools. Excludes development-only dependencies and system components.";
const WINDOWS: &str = "x86_64-pc-windows-msvc";
const DESKTOP: [&str; 3] = [
    "orange-streaming",
    "orange-avatar-worker",
    "orange-media-worker",
];

fn graph(profile: &str) -> Result<(&str, Vec<&'static str>)> {
    let mut bins = DESKTOP.to_vec();
    match profile {
        "windows" | "node" => {
            if profile == "node" {
                bins.remove(0);
            }
            bins.push("orange-team-server");
            if profile == "windows" {
                bins.push("orange-installer-guard");
            }
            Ok((WINDOWS, bins))
        }
        "aarch64-apple-darwin" | "x86_64-apple-darwin" => Ok((profile, bins)),
        _ => Err("expected windows, node, aarch64-apple-darwin or x86_64-apple-darwin".into()),
    }
}

fn cargo(root: &Path, args: &[&str]) -> Result<String> {
    let out = Command::new(std::env::var_os("CARGO").unwrap_or_else(|| "cargo".into()))
        .current_dir(root)
        .args(args)
        .output()?;
    if !out.status.success() {
        return Err(format!(
            "cargo {} failed while resolving release notices: {}",
            args[0],
            String::from_utf8_lossy(&out.stderr)
        )
        .into());
    }
    Ok(String::from_utf8(out.stdout)?)
}

type Dependencies = BTreeMap<String, BTreeSet<String>>;
fn package_keys(tree: &str) -> Result<Dependencies> {
    let mut keys = Dependencies::new();
    for line in tree.lines().filter(|s| !s.trim().is_empty()) {
        let (package, flags) = line.rsplit_once('|').ok_or("missing Cargo features")?;
        let mut fields = package.split_whitespace();
        let name = fields.next().ok_or("empty Cargo package")?;
        let version = fields
            .next()
            .and_then(|s| s.strip_prefix('v'))
            .filter(|s| !s.is_empty())
            .ok_or("missing Cargo version")?;
        let features = flags.strip_suffix(" (*)").unwrap_or(flags);
        keys.entry(format!("{name} {version}")).or_default().extend(
            features
                .split(',')
                .filter(|s| !s.is_empty())
                .map(str::to_owned),
        );
    }
    if keys.is_empty() {
        return Err("empty dependency graph".into());
    }
    Ok(keys)
}

fn locked(lock: &str) -> Result<BTreeMap<String, String>> {
    let lock = lock.parse::<toml_edit::DocumentMut>()?;
    let mut sums = BTreeMap::new();
    for item in lock["package"]
        .as_array_of_tables()
        .ok_or("invalid lockfile")?
    {
        if item.get("source").and_then(|s| s.as_str()) != Some(REGISTRY) {
            continue;
        }
        let sum = item
            .get("checksum")
            .and_then(|s| s.as_str())
            .filter(|s| s.len() == 64 && s.bytes().all(|c| c.is_ascii_hexdigit()))
            .ok_or("missing registry checksum")?;
        let key = format!(
            "{} {}",
            item["name"].as_str().ok_or("missing name")?,
            item["version"].as_str().ok_or("missing version")?
        );
        if sums.insert(key, sum.into()).is_some() {
            return Err("duplicate registry package".into());
        }
    }
    Ok(sums)
}

fn digest(bytes: &[u8]) -> String {
    format!("{:x}", Sha256::digest(bytes))
}
fn read(path: &Path) -> Result<String> {
    let info = path.symlink_metadata()?;
    if !info.is_file() || info.len() > 2 * 1024 * 1024 {
        return Err(format!("invalid notice file {}", path.display()).into());
    }
    let text = fs::read_to_string(path)?.replace("\r\n", "\n");
    if text.trim().is_empty() || text.contains('\0') {
        return Err("empty or binary notice".into());
    }
    Ok(text)
}

fn notice_name(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    [
        "license",
        "licence",
        "unlicense",
        "notice",
        "notices",
        "copyright",
        "copying",
    ]
    .iter()
    .any(|s| {
        lower
            .strip_prefix(s)
            .is_some_and(|tail| tail.is_empty() || tail.starts_with(['.', '-', '_']))
    })
}

struct Catalog {
    sources: Value,
    supplements: Value,
    texts: BTreeMap<String, String>,
}
impl Catalog {
    fn new() -> Result<Self> {
        Ok(Self {
            sources: serde_json::from_str(include_str!("../../../packaging/notices/sources.json"))?,
            supplements: serde_json::from_str(include_str!(
                "../../../packaging/notices/supplements.json"
            ))?,
            texts: BTreeMap::new(),
        })
    }
    fn add(&mut self, text: String) -> String {
        let id = digest(text.as_bytes());
        self.texts.entry(id.clone()).or_insert(text);
        id
    }
    fn component(&mut self, root: &Path, key: &str, p: &Value, checksum: &str) -> Result<Value> {
        let dir = Path::new(p["manifest_path"].as_str().ok_or("missing manifest path")?)
            .parent()
            .ok_or("invalid package path")?;
        let name = p["name"].as_str().ok_or("missing package name")?;
        let mut files = BTreeSet::new();
        for item in fs::read_dir(dir)? {
            let item = item?;
            let file = item
                .file_name()
                .into_string()
                .map_err(|_| "invalid package filename")?;
            if notice_name(&file) && item.file_type()?.is_file() {
                files.insert(file);
            }
        }
        let mut refs = BTreeMap::new();
        let mut review = Vec::new();
        let mut fonts = Vec::new();
        if files.is_empty() {
            let extra = self.supplements[key]
                .as_array()
                .filter(|a| !a.is_empty())
                .ok_or_else(|| {
                    format!(
                        "no packaged notice text for {key}, review this version before packaging"
                    )
                })?
                .clone();
            for file in extra {
                let label = file.as_str().ok_or("invalid supplemental name")?;
                if !label
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b"-_".contains(&b))
                {
                    return Err("unsafe supplemental name".into());
                }
                let text = read(&root.join("packaging/notices").join(format!("{label}.txt")))?;
                let src = &self.sources[label];
                if src["sha256"] != digest(text.as_bytes()) {
                    return Err(format!("changed supplemental notice {label}").into());
                }
                let url = src["url"]
                    .as_str()
                    .ok_or("missing notice source")?
                    .to_owned();
                refs.insert(url, self.add(text));
                match label{
                    "mit-template"=>review.push("Standard MIT reference only. Confirm upstream attribution before distribution."),
                    "objc2"=>review.push("Check upstream notes on generated SDK bindings."),
                    "cc0"=>review.push("Standard CC0 reference for the Cargo declaration."),
                    _=>{}
                }
            }
        }
        if name == "epaint_default_fonts" {
            use ttf_parser::name_id;
            for file in [
                "Hack-Regular.ttf",
                "NotoEmoji-Regular.ttf",
                "Ubuntu-Light.ttf",
                "emoji-icon-font.ttf",
            ] {
                let data = fs::read(dir.join("fonts").join(file))?;
                let face =
                    ttf_parser::Face::parse(&data, 0).map_err(|_| "invalid built-in font")?;
                let names = face
                    .names()
                    .into_iter()
                    .filter(|n| {
                        matches!(
                            n.name_id,
                            name_id::FULL_NAME
                                | name_id::COPYRIGHT_NOTICE
                                | name_id::LICENSE
                                | name_id::LICENSE_URL
                        )
                    })
                    .filter_map(|n| n.to_string())
                    .filter(|s| !s.trim().is_empty())
                    .collect::<BTreeSet<_>>();
                if !names.is_empty() {
                    refs.insert(
                        format!("fonts/{file} metadata"),
                        self.add(names.into_iter().collect::<Vec<_>>().join("\n")),
                    );
                }
                fonts.push(json!({"file":file,"sha256":digest(&data)}));
            }
            for file in [
                "Hack-Regular.txt",
                "OFL.txt",
                "UFL.txt",
                "emoji-icon-font-mit-license.txt",
            ] {
                files.insert(format!("fonts/{file}"));
            }
        }
        if matches!(name, "gl_generator" | "khronos_api") {
            let file = if dir.join("lib.rs").is_file() {
                "lib.rs"
            } else {
                "src/lib.rs"
            };
            let src = fs::read_to_string(dir.join(file))?;
            let line = src
                .lines()
                .next()
                .filter(|s| s.contains("Copyright"))
                .ok_or("missing gl-rs copyright")?;
            refs.insert(
                format!("{file} copyright"),
                self.add(line.trim_start_matches("// ").to_owned()),
            );
        }
        for file in files {
            let text = read(&dir.join(&file))?;
            refs.insert(file, self.add(text));
        }
        let license = p["license"]
            .as_str()
            .filter(|l| !l.is_empty())
            .ok_or_else(|| format!("missing declared license for {key}"))?;
        let mut result = json!({"name":name,"version":p["version"],"license":license,
            "crate_sha256":checksum,"repository":p["repository"],"notices":refs,"review":review});
        if !fonts.is_empty() {
            result["fonts"] = json!(fonts);
        }
        if matches!(name, "block" | "dispatch") {
            result["declared_authors"] = p["authors"].clone();
        }
        Ok(result)
    }
}

fn characters() -> Result<Vec<Value>> {
    let mut assets = Vec::new();
    for id in ["orange-duck", "copper-fox", "studio-fox", "seed-san"] {
        let pack = orange_avatar::builtin(id).ok_or("missing character pack")?;
        let meta: Value = serde_json::from_slice(&pack.manifest)?;
        let attribution = meta["attribution"]
            .as_str()
            .filter(|s| !s.is_empty())
            .ok_or("missing character attribution")?;
        if meta["id"] != id {
            return Err("unexpected character identifier".into());
        }
        assets.push(json!({"id":id,"version":meta["version"],"pack_sha256":pack.digest(),"attribution":attribution}));
    }
    Ok(assets)
}

fn render(profile: &str) -> Result<(String, Value)> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let (target, binaries) = graph(profile)?;
    let mut args = vec![
        "tree",
        "--locked",
        "--target",
        target,
        "--prefix",
        "none",
        "--edges",
        "normal,build",
        "--format",
        "{p}|{f}",
        "--color",
        "never",
    ];
    for bin in &binaries {
        args.extend(["-p", *bin]);
    }
    let mut keys = package_keys(&cargo(&root, &args)?)?;
    let meta: Value = serde_json::from_str(&cargo(
        &root,
        &[
            "metadata",
            "--locked",
            "--format-version=1",
            "--filter-platform",
            target,
        ],
    )?)?;
    let sums = locked(&fs::read_to_string(root.join("Cargo.lock"))?)?;
    let mut catalog = Catalog::new()?;
    let mut packages = BTreeMap::new();
    for p in meta["packages"]
        .as_array()
        .ok_or("missing package metadata")?
    {
        let key = format!(
            "{} {}",
            p["name"].as_str().ok_or("missing package")?,
            p["version"].as_str().ok_or("missing version")?
        );
        let Some(features) = keys.remove(&key) else {
            continue;
        };
        if p["source"].is_null()
            && meta["workspace_members"]
                .as_array()
                .is_some_and(|ids| ids.contains(&p["id"]))
        {
            continue;
        }
        if p["source"] != REGISTRY {
            return Err(format!("unreviewed dependency origin for {key}").into());
        }
        let sum = sums
            .get(&key)
            .ok_or_else(|| format!("unlocked dependency {key}"))?;
        let mut item = catalog.component(&root, &key, p, sum)?;
        if p["name"] == "libsqlite3-sys" && features.contains("bundled") {
            let dir = Path::new(p["manifest_path"].as_str().unwrap())
                .parent()
                .unwrap();
            let header = read(&dir.join("sqlite3/sqlite3.h"))?;
            let version = header
                .lines()
                .find_map(|line| line.strip_prefix("#define SQLITE_VERSION "))
                .ok_or("missing SQLite version")?
                .trim()
                .trim_matches('"');
            let (credit, _) = header
                .split_once("********")
                .ok_or("missing SQLite declaration")?;
            item["bundled_sqlite"] = json!(version);
            item["notices"]["sqlite3/sqlite3.h"] = json!(catalog.add(credit.trim().to_owned()));
        }
        item["features"] = json!(features);
        packages.insert(key, item);
    }
    if !keys.is_empty() || packages.is_empty() {
        return Err(format!("incomplete package metadata: {keys:?}").into());
    }
    let assets = characters()?;
    let mut text = format!(
        "Orange Streaming {VERSION} / {profile} / {target}\n第三方组件与角色署名 · Third-party notices\n\n{SCOPE}\n\n"
    );
    text.push_str("Each entry shows the license declaration from its Cargo manifest. Text identifiers below are SHA-256 digests. See components.json for package checksums and sources.\n\n角色示例 / Built-in character packs\n");
    for a in &assets {
        writeln!(
            text,
            "{}  {}",
            a["id"].as_str().unwrap(),
            a["attribution"].as_str().unwrap()
        )?;
    }
    text.push_str("\nRust dependencies\n");
    for (key, p) in &packages {
        writeln!(text, "\n{key}  [{}]", p["license"].as_str().unwrap())?;
        if let Some(version) = p.get("bundled_sqlite") {
            writeln!(
                text,
                "  SQLite {}  https://sqlite.org/copyright.html",
                version.as_str().unwrap()
            )?;
        }
        if let Some(authors) = p.get("declared_authors") {
            writeln!(text, "  Cargo authors  {authors}")?;
        }
        for note in p["review"].as_array().unwrap() {
            writeln!(text, "  Review  {}", note.as_str().unwrap())?;
        }
        for (path, id) in p["notices"].as_object().unwrap() {
            writeln!(text, "  {}  {path}", id.as_str().unwrap())?;
        }
    }
    for (id, body) in &catalog.texts {
        write!(text, "\n=== SHA-256 {id} ===\n{body}\n")?;
    }
    let manifest = json!({"format":"orange-components/1","release":VERSION,"profile":profile,"target":target,
        "binaries":binaries,"scope":SCOPE,"components":packages.into_values().collect::<Vec<_>>(),
        "characters":assets,"notices_sha256":digest(text.as_bytes())});
    Ok((text, manifest))
}

pub fn generate(profile: &str, dir: &Path) -> Result<()> {
    let (text, manifest) = render(profile)?;
    fs::create_dir_all(dir)?;
    for (file, bytes) in FILES
        .into_iter()
        .zip([text.into_bytes(), serde_json::to_vec_pretty(&manifest)?])
    {
        let mut tmp = tempfile::NamedTempFile::new_in(dir)?;
        std::io::Write::write_all(&mut tmp, &bytes)?;
        tmp.persist_noclobber(dir.join(file))?;
    }
    println!(
        "{} dependencies for {profile}",
        manifest["components"].as_array().unwrap().len()
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn package_keys_keep_versions_and_ignore_duplicate_branches() {
        let result =
            package_keys("same v1.0.0 (proc-macro)|a\n\nsame v1.0.0|b (*)\nsame v2.0.0|\n")
                .unwrap();
        assert_eq!(result.len(), 2);
        assert!(result["same 1.0.0"].len() == 2 && result["same 2.0.0"].is_empty());
        assert!(package_keys("broken").is_err());
        assert!(graph("unknown").is_err());
        assert!(!graph("node").unwrap().1.contains(&"orange-streaming"));
    }
    #[test]
    fn missing_or_changed_supplements_are_errors() {
        let dir = tempfile::tempdir().unwrap();
        let p = json!({"manifest_path":dir.path().join("Cargo.toml"),"name":"new","version":"1","license":"MIT"});
        let mut index = Catalog::new().unwrap();
        assert!(index.component(dir.path(), "new 1", &p, "").is_err());
        index.supplements["new 1"] = json!(["egui"]);
        fs::create_dir_all(dir.path().join("packaging/notices")).unwrap();
        fs::write(dir.path().join("packaging/notices/egui.txt"), "wrong").unwrap();
        assert!(index.component(dir.path(), "new 1", &p, "").is_err());
    }
    #[test]
    fn texts_are_deduplicated_and_all_characters_have_credits() {
        let mut index = Catalog::new().unwrap();
        assert_eq!(index.add("identical".into()), index.add("identical".into()));
        assert_eq!(index.texts.len(), 1);
        assert!(notice_name("LICENSE-THIRD-PARTY") && notice_name("NOTICES.md"));
        assert!(!notice_name("licensed.rs"));
        let assets = characters().unwrap();
        assert_eq!(assets.len(), 4);
        assert!(
            assets
                .iter()
                .any(|a| a["attribution"].as_str().unwrap().contains("VirtualCast"))
        );
    }
}
