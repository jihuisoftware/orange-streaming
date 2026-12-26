//! Only synthetic data under the temporary MSI trial directory.
use super::*;
use orange_program::{
    rundown::Rundown,
    scene::{Deck, ImageStore},
};
use rusqlite::Connection;

pub struct Fixture {
    deck: String,
    presenter: Vec<u8>,
    actor: String,
    identity: Vec<u8>,
    studio_targets: Vec<u8>,
    playlist: Option<Vec<u8>>,
}

impl Fixture {
    pub fn seed(data: &Path, with_playlist: bool) -> Result<Self> {
        let root = data.join("Orange Streaming");
        let studio = root.join("SceneStudio");
        fs::create_dir_all(&studio)?;
        let mut deck = Deck::default();
        let template = include_bytes!("../../../../assets/templates/OrangeLive.orange-scene");
        let scene = ImageStore::new(&root).import_scene_from(&template[..])?;
        ImageStore::new(&studio).import_scene_from(&template[..])?;
        deck.append(scene)?;
        let playlist = if with_playlist {
            // Supply the portable 0.2.97 order format as inert fixture data.
            // The old executable is never expected to create a room playlist.
            use sha2::{Digest, Sha256};
            let mut items = Vec::new();
            for id in [1u32, 2, 1] {
                let scene = deck
                    .scenes
                    .iter()
                    .find(|s| s.id == id)
                    .ok_or("missing fixture scene")?;
                let digest = format!("{:x}", Sha256::digest(serde_json::to_vec(scene)?));
                items.push(
                    serde_json::json!({"entry":{"id":id,"hold":{"kind":"seconds","seconds":3},
                    "transition":{"effect":"cut","duration_ms":0}},"scene_sha256":digest}),
                );
            }
            let bytes = serde_json::to_vec_pretty(
                &serde_json::json!({"version":1,"rounds":2,"items":items}),
            )?;
            fs::write(studio.join("playlist.json"), &bytes)?;
            Some(bytes)
        } else {
            None
        };
        let deck = serde_json::to_string(&deck)?;
        let presenter = serde_json::to_vec(&serde_json::json!({
            "version":1,"name":"中文主持人","opening":"工作台开场白","sheet":Rundown::default()
        }))?;
        fs::write(studio.join("draft.json"), &deck)?;
        fs::write(studio.join("presenter.json"), &presenter)?;
        let studio_targets = orange_credentials::transform(
            &serde_json::to_vec(&serde_json::json!({
                "format":"orange.studio.publish.v1","room":1,"targets":[{
                    "platform":"custom","server":"rtmps://fixture.invalid/app","key":"synthetic-local-only",
                    "canvas":"landscape","trust_anchor":null
                }]
            }))?,
            true,
        )?;
        fs::write(studio.join("publish-targets.dpapi"), &studio_targets)?;
        let actor = orange_avatar::builtin("orange-duck")
            .ok_or("missing test actor")?
            .install(&root.join("characters"))
            .map_err(|e| e.to_string())?;
        let db = Connection::open(root.join("studio.sqlite3"))?;
        db.execute(
            "INSERT OR REPLACE INTO room_scenes(room_id,contents) VALUES(1,?1)",
            [&deck],
        )?;
        // A fresh room generates its relay identity only on first use.
        let synthetic = serde_json::to_vec(&["a".repeat(32), "b".repeat(32)])?;
        let identity = orange_credentials::transform(&synthetic, true)?;
        db.execute(
            "INSERT OR REPLACE INTO relay_identity(id,sealed) VALUES(1,?1)",
            [&identity],
        )?;
        Ok(Self {
            deck,
            presenter,
            actor,
            identity,
            studio_targets,
            playlist,
        })
    }

    pub fn check_local_targets(&self, folder: &Path) -> Result<()> {
        let actual = fs::read(folder.join("SceneStudio/publish-targets.dpapi"))?;
        if actual != self.studio_targets {
            return Err("saved studio targets changed during installation".into());
        }
        let loaded: serde_json::Value =
            serde_json::from_slice(&orange_credentials::transform(&actual, false)?)?;
        if loaded["targets"][0]["key"] != "synthetic-local-only" {
            return Err("saved studio targets could not be reopened".into());
        }
        Ok(())
    }

    pub fn check(&self, data: &Path) -> Result<()> {
        let root = data.join("Orange Streaming");
        let studio = root.join("SceneStudio");
        let db = Connection::open_with_flags(
            root.join("studio.sqlite3"),
            rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY,
        )?;
        let saved: String = db.query_row(
            "SELECT contents FROM room_scenes WHERE room_id=1",
            [],
            |r| r.get(0),
        )?;
        let identity: Vec<u8> =
            db.query_row("SELECT sealed FROM relay_identity WHERE id=1", [], |r| {
                r.get(0)
            })?;
        let keys: [String; 2] =
            serde_json::from_slice(&orange_credentials::transform(&identity, false)?)?;
        if let Some(playlist) = &self.playlist
            && fs::read(studio.join("playlist.json"))? != *playlist
        {
            return Err("changed room playlist".into());
        }
        if identity != self.identity
            || keys.iter().any(|k| k.len() != 32)
            || saved != self.deck
            || fs::read_to_string(studio.join("draft.json"))? != self.deck
            || fs::read(studio.join("presenter.json"))? != self.presenter
        {
            return Err("changed identity, scenes or presenter".into());
        }
        let deck: Deck = serde_json::from_str(&saved)?;
        for scene in &deck.scenes {
            ImageStore::new(&root).load(scene)?;
            ImageStore::new(&studio).load(scene)?;
        }
        if orange_avatar::Pack::from_directory(&root.join("characters").join(&self.actor))
            .map_err(|e| e.to_string())?
            .digest()
            != self.actor
        {
            return Err("changed actor pack".into());
        }
        Ok(())
    }
}

pub fn recover(trial: &Trial, data: &Path, inspect: bool, recordings: usize) -> Result<()> {
    let backup = trial.root.join("升级 备份");
    let command = |action: &'static str| -> Result<bool> {
        Ok(steps::child(
            action,
            std::process::Command::new(trial.folder.join("orange-streaming.exe"))
                .arg(action)
                .arg(&backup)
                .env("LOCALAPPDATA", data),
            Duration::from_secs(90),
        )?
        .success())
    };
    if !command("--backup-profile")?
        || !command("--verify-backup")?
        || command("--restore-profile")?
    {
        return Err("installed backup, verification or overwrite protection failed".into());
    }
    if backup.join("SceneStudio/publish-targets.dpapi").exists() {
        return Err("studio targets included in backup".into());
    }
    if inspect {
        let report = trial.root.join("profile-contents.json");
        let status = steps::child(
            "inspect-backup",
            std::process::Command::new(trial.folder.join("orange-streaming.exe"))
                .arg("--inspect-backup")
                .arg(&backup)
                .arg(&report)
                .env("LOCALAPPDATA", data),
            Duration::from_secs(90),
        )?;
        if !status.success() {
            return Err("installed backup summary failed".into());
        }
        let v: serde_json::Value = serde_json::from_slice(&fs::read(report)?)?;
        let c = &v["contents"];
        if data
            .join("Orange Streaming/SceneStudio/playlist.json")
            .is_file()
            && (c["playlists"] != 1 || c["playlist_entries"] != 3 || c["stale_playlists"] != 0)
        {
            return Err("room playlist did not survive the installed backup check".into());
        }
        if c["sessions"].as_u64().unwrap_or(0) < recordings as u64
            || c["recording_entries"] != recordings
            || c["character_packs"] != 1
            || c["local_rooms"].as_u64().unwrap_or(0) == 0
            || c["studio_rooms"] != 1
            || c["saved_scenes"].as_u64().unwrap_or(0) < 2
            || v["includes_recording_files"] != false
            || v["includes_studio_targets"] != false
        {
            return Err("installed backup summary did not match the fixture".into());
        }
        eprintln!("Installed contents {v}");
    }
    fs::rename(
        data.join("Orange Streaming"),
        trial.root.join("original-profile"),
    )?;
    if !command("--restore-profile")? {
        return Err("installed restore failed".into());
    }
    if data
        .join("Orange Streaming/SceneStudio/publish-targets.dpapi")
        .exists()
    {
        return Err("studio targets included in restored profile".into());
    }
    eprintln!("Installed backup, verification, overwrite refusal and isolated restore passed");
    Ok(())
}
