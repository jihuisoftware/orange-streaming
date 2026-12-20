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
}

impl Fixture {
    pub fn seed(data: &Path) -> Result<Self> {
        let root = data.join("Orange Streaming");
        let studio = root.join("SceneStudio");
        fs::create_dir_all(&studio)?;
        let mut deck = Deck::default();
        let template = include_bytes!("../../../../assets/templates/OrangeLive.orange-scene");
        let scene = ImageStore::new(&root).import_scene_from(&template[..])?;
        ImageStore::new(&studio).import_scene_from(&template[..])?;
        deck.append(scene)?;
        let deck = serde_json::to_string(&deck)?;
        let presenter = serde_json::to_vec(&serde_json::json!({
            "version":1,"name":"中文主持人","opening":"工作台开场白","sheet":Rundown::default()
        }))?;
        fs::write(studio.join("draft.json"), &deck)?;
        fs::write(studio.join("presenter.json"), &presenter)?;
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
        })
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

pub fn recover(trial: &Trial, data: &Path) -> Result<()> {
    let backup = trial.root.join("升级 备份");
    let command = |action: &str| -> Result<bool> {
        Ok(
            std::process::Command::new(trial.folder.join("orange-streaming.exe"))
                .arg(action)
                .arg(&backup)
                .env("LOCALAPPDATA", data)
                .status()?
                .success(),
        )
    };
    if !command("--backup-profile")?
        || !command("--verify-backup")?
        || command("--restore-profile")?
    {
        return Err("installed backup, verification or overwrite protection failed".into());
    }
    fs::rename(
        data.join("Orange Streaming"),
        trial.root.join("original-profile"),
    )?;
    if !command("--restore-profile")? {
        return Err("installed restore failed".into());
    }
    eprintln!("Installed backup, verification, overwrite refusal and isolated restore passed");
    Ok(())
}
