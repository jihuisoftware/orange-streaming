//! Assemble a frozen programme in a job-private media library. Credentials
//! are added by the supervisor only after the scene and lease have been checked.
use super::*;
use orange_program::scene::{Input, Rect, Scene};

pub(super) struct Source {
    pub config: Value,
    pub mode: Option<&'static str>,
    installed: Option<crate::scenes::Installed>,
    _asset: Option<crate::assets::Cached>,
}
fn command(installed: Option<&crate::scenes::Installed>) -> Result<Command> {
    let executable = std::env::current_exe()?;
    #[cfg(test)]
    let executable = std::env::var_os("ORANGE_TEST_TEAM_SERVER")
        .map(std::path::PathBuf::from)
        .unwrap_or(executable);
    let path = executable.with_file_name(if cfg!(windows) {
        "orange-media-worker.exe"
    } else {
        "orange-media-worker"
    });
    let mut cmd = Command::new(path);
    cmd.env_remove("ORANGE_DATABASE_URL");
    for (key, _) in std::env::vars_os() {
        if key.to_string_lossy().starts_with("ORANGE_OUTPUT_")
            || key.to_string_lossy().starts_with("ORANGE_YOUTUBE_")
        {
            cmd.env_remove(key);
        }
    }
    if let Some(pack) = installed {
        let home = if cfg!(target_os = "macos") {
            "HOME"
        } else {
            "LOCALAPPDATA"
        };
        cmd.env(home, pack.root.path());
    }
    Ok(cmd)
}
pub(super) async fn protocol() -> (i32, bool) {
    let Ok(mut cmd) = command(None) else {
        return (0, false);
    };
    let Ok(Ok(output)) = timeout(
        Duration::from_secs(5),
        cmd.arg("--scene-protocol")
            .stdin(Stdio::null())
            .stderr(Stdio::null())
            .kill_on_drop(true)
            .output(),
    )
    .await
    else {
        return (0, false);
    };
    if !output.status.success() {
        return (0, false);
    }
    match serde_json::from_slice::<Value>(&output.stdout) {
        Ok(v) if v["protocol"] == 1 && v["version"] == env!("CARGO_PKG_VERSION") => (
            if v["node_capture"] == 1 { 2 } else { 1 },
            v["lease_protocol"] == 1
                && v["publish_lease_ms"] == orange_program::team::PUBLISH_LEASE_MS,
        ),
        _ => (0, false),
    }
}
impl Source {
    pub fn worker(&self) -> Result<Command> {
        command(self.installed.as_ref())
    }
    async fn check(&self, out: &Output) -> Result<()> {
        let mut config = self.config.clone();
        config["destinations"]=json!(out.profile.destinations.iter().enumerate().map(|(i,d)|json!({
            "id":format!("probe-{i}"),"server":"rtmp://127.0.0.1:9/live","stream_key":format!("check-{i}"),"canvas":d.canvas
        })).collect::<Vec<_>>());
        let payload = format!("{}\n", json!({"preflight":config}));
        if payload.len() > 256 * 1024 {
            return Err("scene configuration too large".into());
        }
        let mut cmd = self.worker()?;
        let mut child = cmd
            .arg("--preflight")
            .kill_on_drop(true)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()?;
        child
            .stdin
            .take()
            .ok_or("missing probe pipe")?
            .write_all(payload.as_bytes())
            .await?;
        let result = child.wait_with_output().await?;
        if !result.status.success() || result.stdout.len() > 128 * 1024 {
            return Err("scene probe failed".into());
        }
        let report: orange_program::preflight::Report = serde_json::from_slice(&result.stdout)?;
        if !report.ready() {
            return Err("scene dependencies unavailable".into());
        }
        Ok(())
    }
}
fn config() -> Value {
    json!({"listen":"127.0.0.1:0","app":"live","stream_key":"native"})
}
async fn host(
    pool: &Pool,
    out: &Output,
    job: &Job,
) -> Result<(Value, Option<crate::assets::Cached>)> {
    let cached = if let Some(digest) = &job.asset_digest {
        Some(
            crate::assets::resolve(pool, out.profile.team, digest)
                .await?
                .ok_or("asset unavailable")?,
        )
    } else {
        None
    };
    let asset =
        cached
            .as_ref()
            .map(|c| c.asset.clone())
            .unwrap_or_else(|| orange_avatar::Asset::Builtin {
                id: out.profile.actor.clone(),
            });
    let mut sheet = job.draft.rundown.clone();
    sheet.freeze(Some(asset.content_digest()?));
    let start = programme_start(
        &mut sheet,
        job.generation,
        job.scene_protocol > 0,
        &job.draft.opening,
    );
    let opening = if job.generation > 1 {
        ""
    } else {
        &job.draft.opening
    };
    let mut data =
        json!({"name":job.character_name,"opening":opening,"rundown":sheet,"asset":asset});
    if let Some(mode) = start {
        data["team_programme"] = json!(mode);
    }
    Ok((data, cached))
}
fn programme_start(
    sheet: &mut orange_program::rundown::Rundown,
    generation: i32,
    matched: bool,
    opening: &str,
) -> Option<orange_program::team::programme::Start> {
    use orange_program::team::programme::Start;
    if generation > 1 {
        sheet.opening_gestures.clear();
    }
    if matched && sheet.scripted(opening) {
        Some(if generation > 1 {
            Start::AwaitSegment
        } else {
            Start::Automatic
        })
    } else {
        if generation > 1 {
            // A legacy node cannot guarantee an explicit operator restart.
            sheet.items.clear();
            sheet.looping = false;
        }
        None
    }
}

#[test]
fn legacy_replacements_do_not_receive_the_frozen_segments() {
    use orange_program::team::programme::Start;
    let mut sheet =
        serde_json::from_value(json!({"items":[{"title":"One","text":"test"}],"looping":true}))
            .unwrap();
    assert_eq!(programme_start(&mut sheet, 1, false, ""), None);
    assert_eq!(
        programme_start(&mut sheet, 1, true, ""),
        Some(Start::Automatic)
    );
    assert_eq!(
        programme_start(&mut sheet, 2, true, ""),
        Some(Start::AwaitSegment)
    );
    assert!(sheet.looping && sheet.items.len() == 1);
    assert_eq!(programme_start(&mut sheet, 2, false, ""), None);
    assert!(!sheet.looping && sheet.items.is_empty());
    assert_eq!(programme_start(&mut sheet, 3, true, ""), None);
}

async fn installed(
    pool: &Pool,
    out: &Output,
    job: &Job,
    digest: &str,
    backup: bool,
    root: std::sync::Arc<tempfile::TempDir>,
) -> Result<Source> {
    let mut pack = crate::scenes::install(pool, out.profile.team, digest, root).await?;
    let mut data = config();
    let mut cached = None;
    if pack.scene.layers.iter().any(|layer| layer.needs_capture()) {
        if backup || out.scene_protocol < 2 {
            return Err("local capture unavailable".into());
        }
        let grant = out.local.as_ref().ok_or("no local grant")?;
        let bindings = grant.apply(digest, &mut pack.scene)?;
        data["captures"] = json!(bindings);
        // The worker validates the same protected startup in preflight.
        data["team_switch"] = json!({"start_covered":true,"backup":null});
    }
    if backup {
        if pack.scene.host().is_some() {
            return Err("backup requires a host".into());
        }
        pack.scene.tone = false;
        for layer in &mut pack.scene.layers {
            if let Input::Media { clip } = &mut layer.input {
                clip.audio.muted = true;
                clip.repeat = true;
            }
        }
    } else if pack.scene.host().is_some() {
        let (actor, a) = host(pool, out, job).await?;
        data["scene_host"] = actor;
        cached = a;
    }
    data["scene"] = json!(pack.scene);
    let source = Source {
        config: data,
        mode: Some(if backup { "backup" } else { "primary" }),
        installed: Some(pack),
        _asset: cached,
    };
    timeout(Duration::from_secs(45), source.check(out)).await??;
    Ok(source)
}
pub(super) async fn prepare(pool: &Pool, out: &Output, job: &Job) -> Result<Source> {
    let mut data = config();
    let Some(main) = job.scene.as_deref() else {
        let (actor, cached) = host(pool, out, job).await?;
        data["native"] = actor;
        return Ok(Source {
            config: data,
            mode: None,
            installed: None,
            _asset: cached,
        });
    };
    let root = std::sync::Arc::new(tempfile::tempdir()?);
    // Both packages use the same private, content-addressed run library.
    // A slow primary on a replacement node cannot indefinitely delay fallback.
    let primary = async {
        let future = installed(pool, out, job, main, false, root.clone());
        if job.generation > 1 {
            timeout(Duration::from_secs(12), future)
                .await
                .ok()
                .and_then(Result::ok)
        } else {
            future.await.ok()
        }
    };
    let safety = async {
        let digest = job.backup.as_deref()?;
        timeout(
            Duration::from_secs(20),
            installed(pool, out, job, digest, true, root.clone()),
        )
        .await
        .ok()
        .and_then(Result::ok)
    };
    let (primary, backup) = tokio::join!(primary, safety);
    if let Some(mut ready) = primary {
        let covered = job.generation > 1 || ready.config["captures"].is_object();
        if covered {
            ready.mode = Some(if backup.is_some() { "backup" } else { "slate" });
        }
        ready.config["team_switch"] =
            json!({"start_covered":covered,"backup":backup.map(|b|b.config["scene"].clone())});
        return Ok(ready);
    }
    if let Some(backup) = backup {
        return Ok(backup);
    }
    // A dependency-free pause slate is safe even if both packages are lost.
    let mut scene = Scene::new(1, "节目暂歇".into());
    scene.background = [19, 29, 42];
    for x in [460, 510] {
        scene.add(Input::Solid {
            rgb: [255, 144, 65],
        })?;
        let last = scene.layers.last_mut().unwrap();
        last.landscape.bounds = Rect {
            x,
            y: 410,
            w: 30,
            h: 180,
        };
        last.portrait.bounds = Rect {
            x,
            y: 448,
            w: 30,
            h: 104,
        };
    }
    data["scene"] = json!(scene);
    Ok(Source {
        config: data,
        mode: Some("slate"),
        installed: None,
        _asset: None,
    })
}
