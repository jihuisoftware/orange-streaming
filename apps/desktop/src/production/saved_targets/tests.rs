//! The system vault is exercised only by the explicit Mac fixture below.
use super::super::{Canvas, Platform};
use super::*;
use keychain::{DENIED, Entry, FILE, Vault};
use std::{
    collections::HashMap,
    fs,
    sync::{
        Mutex,
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
    time::{Duration, Instant},
};

const SECRET: &str = "fixture-route?ticket=example%2Fprivate";
type Gate = (mpsc::Sender<()>, mpsc::Receiver<()>);

#[derive(Default)]
struct Fake {
    data: Mutex<HashMap<String, Vec<u8>>>,
    refuse: AtomicBool,
    gate: Mutex<Option<Gate>>,
}

impl Vault for Arc<Fake> {
    fn get(&self, key: &str) -> Result<Option<Vec<u8>>> {
        if let Some((entered, release)) = self.gate.lock().unwrap().take() {
            let _ = entered.send(());
            release
                .recv_timeout(Duration::from_secs(6))
                .map_err(|_| DENIED)?;
        }
        if self.refuse.load(Ordering::Relaxed) {
            return Err(DENIED);
        }
        Ok(self.data.lock().unwrap().get(key).cloned())
    }
    fn put(&self, key: &str, data: &[u8]) -> Result<()> {
        if self.refuse.load(Ordering::Relaxed) {
            return Err(DENIED);
        }
        self.data
            .lock()
            .unwrap()
            .insert(key.to_owned(), data.to_vec());
        Ok(())
    }
    fn remove(&self, key: &str) -> Result<()> {
        if self.refuse.load(Ordering::Relaxed) {
            return Err(DENIED);
        }
        self.data.lock().unwrap().remove(key).ok_or(CHANGED)?;
        Ok(())
    }
}

fn routes() -> Vec<Destination> {
    vec![
        Destination {
            server: "rtmps://one.example/live".into(),
            key: SECRET.into(),
            canvas: Canvas::Portrait,
            platform: Platform::Bilibili,
            ..Default::default()
        },
        Destination {
            server: "rtmp://two.example/live".into(),
            key: "second-route".into(),
            canvas: Canvas::Landscape,
            ..Default::default()
        },
    ]
}

fn room<V: Vault + 'static>(path: &Path, id: i64, vault: V) -> Local {
    Local {
        room: Some(Room {
            id,
            store: Arc::new(Entry::new(path, id, vault)),
        }),
        ..Default::default()
    }
}

#[derive(Default)]
struct Draft {
    targets: Vec<Destination>,
    external: bool,
    revision: u64,
}
impl Draft {
    fn wait(&mut self, local: &mut Local) -> Result<Option<&'static str>> {
        let start = Instant::now();
        loop {
            let note = local.poll(&mut self.targets, self.external, &mut self.revision)?;
            if local.running.is_none() {
                return Ok(note);
            }
            assert!(start.elapsed() < Duration::from_secs(10));
            std::thread::sleep(Duration::from_millis(2));
        }
    }
    fn begin(&mut self, local: &mut Local, action: Action) -> Result<()> {
        local.submit(
            &egui::Context::default(),
            Request::Review(action),
            &self.targets,
            self.external,
        )?;
        self.wait(local)?;
        assert!(local.pending.is_some());
        Ok(())
    }
    fn confirm(&mut self, local: &mut Local) -> Result<()> {
        let p = local.pending.take().unwrap();
        local.submit(
            &egui::Context::default(),
            Request::Confirm(p),
            &self.targets,
            self.external,
        )?;
        let note = self.wait(local)?.unwrap();
        assert!(!note.contains(SECRET));
        assert!(!local.pending());
        Ok(())
    }
}

fn exercise(mut local: Local, root: &Path, reopen: impl Fn() -> Local) -> Result<()> {
    let mut draft = Draft {
        targets: routes(),
        ..Default::default()
    };
    draft.begin(&mut local, Action::Save)?;
    assert!(!root.join(FILE).exists());
    draft.confirm(&mut local)?;
    let marker = fs::read(root.join(FILE)).unwrap();
    assert_eq!(marker.len(), 32);
    assert_eq!(fs::read_dir(root).unwrap().count(), 1);
    assert!(!marker.windows(SECRET.len()).any(|w| w == SECRET.as_bytes()));
    drop(local);
    let mut local = reopen();
    let mut draft = Draft::default();
    assert!(!local.pending());
    draft.begin(&mut local, Action::Load)?;
    assert!(draft.targets.is_empty());
    let p = local.pending.as_mut().unwrap();
    assert_eq!(p.choices.len(), 2);
    assert!(!label(1, &p.choices[0].1, false).contains(SECRET));
    p.choices[1].0 = false;
    draft.confirm(&mut local)?;
    assert!(draft.targets == routes()[..1]);
    assert_eq!(draft.revision, 1);
    draft.begin(&mut local, Action::Save)?;
    draft.confirm(&mut local)?;
    draft.targets.clear();
    draft.external = true;
    draft.begin(&mut local, Action::Load)?;
    assert_eq!(local.pending.as_ref().unwrap().choices.len(), 1);
    draft.confirm(&mut local)?;
    assert!(draft.targets == routes()[..1]);
    draft.begin(&mut local, Action::Delete)?;
    draft.confirm(&mut local)?;
    assert!(draft.targets == routes()[..1]);
    assert_eq!(draft.revision, 2);
    assert!(local.room.unwrap().store.snapshot()?.is_none());
    Ok(())
}

#[test]
fn opaque_room_reference_and_explicit_selective_load() {
    let dir = tempfile::tempdir().unwrap();
    let vault = Arc::new(Fake::default());
    let open = || room(dir.path(), 2, vault.clone());
    exercise(open(), dir.path(), open).unwrap();
    assert!(vault.data.lock().unwrap().is_empty());
}

#[test]
fn copied_marker_and_changed_storage_never_authorize_another_room_or_draft() {
    let dir = tempfile::tempdir().unwrap();
    let other = tempfile::tempdir().unwrap();
    let vault = Arc::new(Fake::default());
    let mut local = room(dir.path(), 1, vault.clone());
    let mut draft = Draft {
        targets: routes(),
        ..Default::default()
    };
    draft.begin(&mut local, Action::Save).unwrap();
    draft.confirm(&mut local).unwrap();
    let marker = dir.path().join(FILE);
    fs::copy(&marker, other.path().join(FILE)).unwrap();
    for mut wrong in [
        room(dir.path(), 2, vault.clone()),
        room(other.path(), 1, vault.clone()),
    ] {
        assert!(draft.begin(&mut wrong, Action::Load).is_err());
    }
    let original = vault.data.lock().unwrap().clone();
    let account = original.keys().next().unwrap();
    assert_eq!(account.len(), 64);
    assert!(account.chars().all(|c| c.is_ascii_hexdigit()));
    for action in [Action::Load, Action::Delete, Action::Save] {
        *vault.data.lock().unwrap() = original.clone();
        draft.begin(&mut local, action).unwrap();
        vault
            .data
            .lock()
            .unwrap()
            .insert(account.clone(), b"changed".to_vec());
        assert_eq!(draft.confirm(&mut local), Err(CHANGED));
        assert_eq!(vault.data.lock().unwrap()[account], b"changed");
        assert!(draft.targets == routes());
        assert_eq!(draft.revision, 0);
    }
    assert_eq!(draft.begin(&mut local, Action::Load), Err(INVALID));
    *vault.data.lock().unwrap() = original.clone();
    draft.begin(&mut local, Action::Load).unwrap();
    vault.refuse.store(true, Ordering::Relaxed);
    assert_eq!(draft.confirm(&mut local), Err(DENIED));
    assert_eq!(draft.begin(&mut local, Action::Save), Err(DENIED));
    assert!(*vault.data.lock().unwrap() == original);
    vault.refuse.store(false, Ordering::Relaxed);
    fs::write(marker, [0; 33]).unwrap();
    assert_eq!(draft.begin(&mut local, Action::Load), Err(INVALID));
    assert!(draft.targets == routes());
}

#[test]
fn stalled_prompt_does_not_block_or_restore_a_cancelled_selection() {
    let dir = tempfile::tempdir().unwrap();
    let vault = Arc::new(Fake::default());
    let mut local = room(dir.path(), 1, vault.clone());
    let mut draft = Draft {
        targets: routes(),
        ..Default::default()
    };
    draft.begin(&mut local, Action::Save).unwrap();
    draft.confirm(&mut local).unwrap();
    for close in [false, true] {
        draft.begin(&mut local, Action::Load).unwrap();
        let (started, entered) = mpsc::channel();
        let (release, wait) = mpsc::channel();
        *vault.gate.lock().unwrap() = Some((started, wait));
        let pending = local.pending.take().unwrap();
        local
            .submit(
                &Default::default(),
                Request::Confirm(pending),
                &draft.targets,
                false,
            )
            .unwrap();
        entered.recv_timeout(Duration::from_secs(5)).unwrap();
        assert!(local.pending());
        assert_eq!(
            local.poll(&mut draft.targets, false, &mut draft.revision),
            Ok(None)
        );
        if close {
            local.cancel();
        } else {
            draft.targets.pop();
            assert!(
                local
                    .poll(&mut draft.targets, false, &mut draft.revision)
                    .is_err()
            );
        }
        release.send(()).unwrap();
        assert!(!local.pending());
        assert_eq!(draft.revision, 0);
    }
    assert!(draft.targets == routes()[..1]);
}

#[cfg(target_os = "macos")]
#[test]
#[ignore = "uses a fresh synthetic publishing entry in the current Mac user's keychain"]
fn native_synthetic_keychain_round_trip() {
    let dir = tempfile::tempdir().unwrap();
    let open = || room(dir.path(), 2, keychain::System);
    let result = exercise(open(), dir.path(), open);
    let store = open().room.unwrap().store;
    if let Ok(Some(remaining)) = store.snapshot() {
        store
            .delete(&remaining)
            .expect("could not clean up the temporary Mac entry");
    }
    result.unwrap();
}
