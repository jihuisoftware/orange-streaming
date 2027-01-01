use super::*;
mod pet_street;
pub(crate) use pet_street::install_pet_street;

pub(crate) fn install_starter(root: &Path, product: bool) -> (i64, Deck) {
    drop(Studio::new(root).unwrap());
    let kind = if product {
        starters::Example::Product
    } else {
        starters::Example::Street
    };
    let example = starters::Preview::load(root, kind, &RUN).unwrap();
    let id = example.install(root, &RUN).unwrap();
    let folder = rooms::Catalog::read(root).unwrap().path(root, id).unwrap();
    let deck = Draft::read(&folder.join("draft.json")).unwrap();
    (id, deck)
}
mod playlist;
use crate::scene_studio::tests::{duck, edit, fixture, local_camera, no_native_data};
use orange_program::{
    presenter::Presenter,
    rundown::{Kind, Segment},
    standby::Slate,
    video::{Rate, Resolution},
};
use serde_json::{Value, json};

const ENCODER: &str = "bc1df2a3560d49cc81afc203abcde937";
const VOICE: &str = "local-mandarin-must-not-travel";
const PRIVATE: &str = "profile-credential-must-not-travel";
const FILE: &str = "room.orange-room";
static RUN: AtomicBool = AtomicBool::new(false);

fn fox() -> Pack {
    let mut pack = orange_avatar::builtin("studio-fox").unwrap();
    let mut meta: Value = serde_json::from_slice(&pack.manifest).unwrap();
    meta["id"] = "migration-fox".into();
    pack.manifest = serde_json::to_vec(&meta).unwrap();
    pack
}

fn fixture_header(base: &Path) -> Header {
    let mut deck = Deck::default();
    let mut scene = fixture(&ImageStore::new(base));
    local_camera(&mut scene);
    let mut other = scene.clone();
    other.name = "第二镜头".into();
    let Input::Avatar { digest } = &mut other.layers.last_mut().unwrap().input else {
        panic!()
    };
    *digest = fox().install(&base.join("characters")).unwrap();
    deck.append(other).unwrap();
    deck.append(scene).unwrap();
    let key = duck().content_digest().unwrap().to_owned();
    let mut presenter = Plan {
        name: "小橘 · 卡通鸭".into(),
        opening: "欢迎来到试播间".into(),
        preferred_actor: Some(key.clone()),
        standby: Slate {
            message: "马上回来".into(),
        },
        ..Default::default()
    };
    let mut profile = Presenter {
        persona: "讲解员".into(),
        background: "橙园".into(),
        ..Default::default()
    };
    profile.voice.id = VOICE.into();
    profile.voice.rate_percent = 105;
    presenter.sheet.presenters.insert(key, profile);
    presenter.sheet.items.push(Segment {
        gestures: vec![orange_program::gesture::script::Mark {
            action: orange_program::gesture::Action::Greet,
            at_ms: 600,
        }],
        title: "杯子".into(),
        text: "这是今天的试播杯。".into(),
        kind: Kind::Product,
    });
    presenter
        .sheet
        .materials
        .cards
        .push(orange_program::materials::Card {
            title: "杯子".into(),
            facts: "容量三百毫升".into(),
            code: "cup".into(),
            approved: true,
            ..Default::default()
        });
    Header {
        title: "跨端演播室".into(),
        deck,
        presenter,
        video: Profile {
            resolution: Resolution::P1080,
            rate: Rate::Fps30,
            bitrate_kbps: 5400,
            encoder: Some(ENCODER.into()),
        },
        actors: BTreeSet::new(),
        playlist: None,
        cards: None,
    }
}

fn original(base: &Path) -> Outgoing {
    Outgoing {
        header: fixture_header(base),
        profile: base.into(),
        store: ImageStore::new(base),
        selected: None,
        playlist_note: None,
        available_cards: None,
        card_note: None,
    }
}

#[cfg(windows)]
fn legacy(path: &Path) {
    let dir = tempfile::tempdir().unwrap();
    let base = dir.path();
    let connection = rusqlite::Connection::open(base.join("studio.sqlite3")).unwrap();
    connection.execute_batch("CREATE TABLE rooms(id INTEGER PRIMARY KEY,title TEXT NOT NULL,opening TEXT NOT NULL,revision INTEGER NOT NULL);
        INSERT INTO rooms VALUES(1,'旧房间','原开场',8);").unwrap();
    let mut store = crate::room::RoomStore::initialize(connection).unwrap();
    let fixture = fixture_header(base);
    let mut room = store.load().unwrap();
    room.title = fixture.title;
    room.opening = fixture.presenter.opening;
    room.rundown = fixture.presenter.sheet;
    store.save(&mut room).unwrap();
    store.save_scenes(&mut room, &fixture.deck).unwrap();
    store.save_video(room.id, &fixture.video).unwrap();
    store
        .save_standby(room.id, &fixture.presenter.standby)
        .unwrap();
    let db = rusqlite::Connection::open(base.join("studio.sqlite3")).unwrap();
    db.execute(
        "INSERT INTO relay_destinations VALUES(1,?1)",
        [PRIVATE.as_bytes()],
    )
    .unwrap();
    db.execute(
        "INSERT INTO relay_identity VALUES(1,?1)",
        [PRIVATE.as_bytes()],
    )
    .unwrap();
    db.execute("INSERT INTO room_monitor VALUES(1,?1,?1,100,0)", [PRIVATE])
        .unwrap();
    room.title.push('!');
    assert!(store.portable_room(&room, base).is_err());
    room.title.pop();
    let revision = room.revision;
    store
        .portable_room(&room, base)
        .unwrap()
        .export(path, true, &RUN)
        .unwrap();
    assert_eq!(store.load().unwrap().revision, revision);
    assert_eq!(
        db.query_row(
            "SELECT sealed FROM relay_destinations WHERE id=1",
            [],
            |r| r.get::<_, Vec<u8>>(0)
        )
        .unwrap(),
        PRIVATE.as_bytes()
    );
}

fn edited(header: &mut Header) {
    let index = header.deck.selected_index();
    edit(&mut header.deck.scenes[index]);
    header.presenter.opening = "移交后试播".into();
}

fn receive(path: &Path, back: Option<&Path>, expect_edits: bool) -> Value {
    let bytes = fs::read(path).unwrap();
    no_native_data(&bytes);
    for private in [VOICE, ENCODER, PRIVATE] {
        assert!(
            !bytes
                .windows(private.len())
                .any(|w| w == private.as_bytes())
        );
    }
    let author = tempfile::tempdir().unwrap();
    let mut expected = fixture_header(author.path());
    expected.portable(true);
    if expect_edits {
        edited(&mut expected);
    }
    let input = Incoming::preview(path.into()).unwrap();
    assert_eq!(
        serde_json::to_value(&input.header).unwrap(),
        serde_json::to_value(&expected).unwrap()
    );
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path().join("SceneStudio");
    let initial = Studio::new(&root).unwrap();
    assert_eq!(input.install(&root, &RUN).unwrap(), 2);
    assert!(
        Incoming::preview(path.into())
            .unwrap()
            .install(&root, &RUN)
            .is_err()
    );
    assert_eq!(initial.rooms.id, 1);
    let dir = root.join("rooms/2");
    let mut desk = Studio::in_room(&root, 2).unwrap();
    assert!(!desk.production.busy());
    assert!(desk.editor.programme_host().is_none());
    let loaded = Outgoing::studio(&desk).unwrap();
    let mut checked = loaded.header;
    assert!(
        checked
            .deck
            .scenes
            .iter()
            .all(|scene| scene.bindings().is_empty())
    );
    let cameras = checked
        .deck
        .scenes
        .iter()
        .flat_map(|scene| &scene.layers)
        .filter(|l| matches!(l.input, Input::Capture { .. }))
        .collect::<Vec<_>>();
    assert_eq!(cameras.len(), 2);
    assert!(cameras.iter().all(|l| l.capture_size == Some([1280, 720])
        && l.video_delay_ms == 120
        && l.masks.len() == 1
        && l.needs_capture()));
    assert_eq!(checked.presenter.confirm_voice.len(), 1);
    assert!(
        checked
            .presenter
            .sheet
            .presenters
            .values()
            .all(|p| p.voice.id.is_empty())
    );
    checked.portable(true);
    assert_eq!(
        serde_json::to_value(&checked).unwrap(),
        serde_json::to_value(&expected).unwrap()
    );
    let store = ImageStore::new(&root);
    for scene in &checked.deck.scenes {
        store.load(scene).unwrap();
        for key in scene.media_files() {
            store.open_clip(key).unwrap();
        }
    }
    let actor = fox().digest();
    assert_eq!(
        team::matched(&root, &actor)
            .unwrap()
            .read()
            .unwrap()
            .digest(),
        actor
    );
    if let Some(out) = back {
        edited(&mut checked);
        desk.draft.save(&checked.deck).unwrap();
        checked.presenter.save(&dir.join("presenter.json")).unwrap();
        drop(desk);
        desk = Studio::in_room(&root, 2).unwrap();
        Outgoing::studio(&desk)
            .unwrap()
            .export(out, true, &RUN)
            .unwrap();
    }
    json!({"os":std::env::consts::OS,"arch":std::env::consts::ARCH,"version":env!("CARGO_PKG_VERSION"),
        "sha256":format!("{:x}",Sha256::digest(&bytes)),"bytes":bytes.len(),
        "scenes":desk.editor.saved_scenes().len(),"actor_digest":actor,
        "rebind_captures":2,"rebind_voices":checked.presenter.confirm_voice.len(),"seen_edits":expect_edits,"output_started":desk.production.busy()})
}

#[cfg(windows)]
#[test]
fn room_card_decks_handoff_requires_opt_in_and_freezes_the_saved_copy() {
    let dir = tempfile::tempdir().unwrap();
    let base = dir.path();
    let db = crate::room::RoomStore::initialize(rusqlite::Connection::open_in_memory().unwrap())
        .unwrap();
    let room = db.load().unwrap();
    let mut d = CardDeck::from_json(include_bytes!(
        "../../../../../assets/templates/PetStreet.orange-cards"
    ))
    .unwrap();
    d.cards[0].text = "private frozen overlay".into();
    let rev = db.save_card_deck(room.id, 0, Some(&d)).unwrap();
    let mut dialog = Panel::default();
    dialog.export_selection(db.portable_room(&room, base));
    assert!(!dialog.include_cards);
    let mut selected = *dialog.outgoing.take().unwrap();
    assert!(selected.header.cards.is_none());
    assert_eq!(selected.available_cards.as_ref(), Some(&d));
    let default = base.join("default.orange-room");
    db.portable_room(&room, base)
        .unwrap()
        .export(&default, false, &RUN)
        .unwrap();
    assert!(Incoming::preview(default).unwrap().header.cards.is_none());
    db.save_card_deck(room.id, rev, None).unwrap();
    selected.header.cards = selected.available_cards.take();
    let consent = base.join("consent.orange-room");
    selected.export(&consent, false, &RUN).unwrap();
    let incoming = Incoming::preview(consent).unwrap();
    assert_eq!(incoming.header.cards.as_ref(), Some(&d));
    let root = base.join("SceneStudio");
    let _studio = Studio::new(&root).unwrap();
    let id = incoming.install(&root, &RUN).unwrap();
    assert_eq!(
        cards::read(&root.join("rooms").join(id.to_string()).join(cards::FILE)).unwrap(),
        d
    );
    assert!(db.card_deck().unwrap().1.is_none());
}

#[cfg(windows)]
#[test]
fn room_playlist_handoff_needs_matching_opted_in_cards_and_never_auto_starts() {
    let dir = tempfile::tempdir().unwrap();
    let db = crate::room::RoomStore::initialize(rusqlite::Connection::open_in_memory().unwrap())
        .unwrap();
    let room = db.load().unwrap();
    let d = CardDeck::from_json(include_bytes!(
        "../../../../../assets/templates/PetStreet.orange-cards"
    ))
    .unwrap();
    let list = Preset::linked_example(&db.scenes().unwrap().scenes, &d);
    db.save_card_deck(room.id, 0, Some(&d)).unwrap();
    db.save_playlist(room.id, 0, Some(&list)).unwrap();
    let mut panel = Panel::default();
    panel.export_selection(db.portable_room(&room, dir.path()));
    assert!(!panel.include_cards && !panel.include_playlist);
    let mut frozen = *panel.outgoing.take().unwrap();
    db.save_card_deck(room.id, 1, None).unwrap();
    let stale = db.portable_room(&room, dir.path()).unwrap();
    assert!(stale.header.playlist.is_none() && stale.playlist_note.is_some());
    frozen.header.cards = frozen.available_cards.take();
    let out = dir.path().join("with-list.orange-room");
    frozen.export(&out, false, &RUN).unwrap();
    let incoming = Incoming::preview(out).unwrap();
    assert_eq!(incoming.header.playlist.as_ref(), Some(&list));
    let root = dir.path().join("SceneStudio");
    let _initial = Studio::new(&root).unwrap();
    let id = incoming.install(&root, &RUN).unwrap();
    let dst = root.join("rooms").join(id.to_string());
    assert_eq!(Preset::read_room(&dst).unwrap(), Some(list));
    assert_eq!(cards::read(&dst.join(cards::FILE)).unwrap(), d);
    let restored = Studio::in_room(&root, id).unwrap();
    assert!(!restored.production.busy() && !restored.production.unsaved_playlist());
}

#[test]
fn room_roundtrip_preserves_selected_layout_and_content_without_machine_bindings() {
    let tmp = tempfile::tempdir().unwrap();
    let a = tmp.path().join(FILE);
    let b = tmp.path().join("back.orange-room");
    #[cfg(windows)]
    legacy(&a);
    #[cfg(not(windows))]
    original(tmp.path()).export(&a, true, &RUN).unwrap();
    let before = receive(&a, Some(&b), false);
    let after = receive(&b, None, true);
    assert_ne!(before["sha256"], after["sha256"]);
}
#[test]
fn broken_or_replaced_packages_and_cancellation_do_not_publish_rooms() {
    let tmp = tempfile::tempdir().unwrap();
    let path = tmp.path().join(FILE);
    original(tmp.path()).export(&path, true, &RUN).unwrap();
    let good = fs::read(&path).unwrap();
    assert!(original(tmp.path()).export(&path, true, &RUN).is_err());
    assert_eq!(fs::read(&path).unwrap(), good);
    let cancelled = AtomicBool::new(true);
    let out = tmp.path().join("aborted.orange-room");
    assert!(original(tmp.path()).export(&out, true, &cancelled).is_err());
    assert!(!out.exists());
    let receiver = tempfile::tempdir().unwrap();
    let root = receiver.path().join("SceneStudio");
    let _desk = Studio::new(&root).unwrap();
    assert!(
        Incoming::preview(path.clone())
            .unwrap()
            .install(&root, &cancelled)
            .is_err()
    );
    let mut corrupted = good.clone();
    corrupted[16] ^= 1;
    fs::write(&path, corrupted).unwrap();
    assert!(Incoming::preview(path.clone()).is_err());
    let header = u32::from_le_bytes(good[8..12].try_into().unwrap()) as usize;
    for index in [12 + header + 32 + 16, good.len() - 1, good.len()] {
        let mut invalid = good.clone();
        if index == good.len() {
            invalid.push(0);
        } else {
            invalid[index] ^= 1;
        }
        fs::write(&path, invalid).unwrap();
        assert!(
            Incoming::preview(path.clone())
                .unwrap()
                .install(&root, &RUN)
                .is_err()
        );
    }
    fs::write(&path, &good).unwrap();
    let selected = Incoming::preview(path.clone()).unwrap();
    let mut replacement = original(tmp.path());
    replacement.header.title = "不同房间".into();
    replacement.export(&out, false, &RUN).unwrap();
    fs::copy(&out, &path).unwrap();
    assert!(selected.install(&root, &RUN).is_err());
    assert_eq!(rooms::Catalog::read(&root).unwrap().ids().count(), 1);
    assert!(!root.join("rooms/2").exists());
    assert!(!receiver.path().join("characters").exists());
    let template = Incoming::preview(path).unwrap();
    assert!(template.header.actors.is_empty());
    template.install(&root, &RUN).unwrap();
    assert!(!receiver.path().join("characters").exists());
}
#[test]
#[ignore = "native room handoff. Supply a new output directory and the previous package for edit/verify"]
fn native_room_handoff() {
    let stage = std::env::var("ORANGE_ROOM_STAGE").unwrap();
    let dir = PathBuf::from(std::env::var_os("ORANGE_ROOM_OUT").unwrap());
    fs::create_dir(&dir).unwrap();
    let package = dir.join(FILE);
    let input = || PathBuf::from(std::env::var_os("ORANGE_ROOM_IN").unwrap());
    let mut report = match stage.as_str() {
        #[cfg(windows)]
        "send" => {
            legacy(&package);
            receive(&package, None, false)
        }
        "edit" => receive(&input(), Some(&package), false),
        "verify" => receive(&input(), None, true),
        _ => panic!("invalid handoff stage"),
    };
    if std::env::var_os("ORANGE_ROOM_WITH_PLAYLIST").is_some() {
        report["playlist"] = playlist::exchange(&stage, &dir);
    }
    eprintln!("{report}");
    fs::write(
        dir.join("room.json"),
        serde_json::to_vec_pretty(&report).unwrap(),
    )
    .unwrap();
}

pub(crate) fn install_playback_fixture(root: &Path) -> Deck {
    let path=PathBuf::from(std::env::var_os("ORANGE_ROOM_IN")
        .expect("set ORANGE_ROOM_IN to the room.orange-room produced by native_room_handoff (see docs/scene-studio.md)"));
    let room = Incoming::preview(path).unwrap();
    let tmp = tempfile::tempdir().unwrap();
    let mut expected = fixture_header(tmp.path());
    expected.portable(true);
    if std::env::var_os("ORANGE_ROOM_EDITED").is_some() {
        edited(&mut expected);
    }
    assert_eq!(
        serde_json::to_value(&room.header).unwrap(),
        serde_json::to_value(&expected).unwrap()
    );
    fs::create_dir_all(root).unwrap();
    assert_eq!(room.install(root, &RUN).unwrap(), 2);
    Draft::read(&root.join("rooms/2/draft.json")).unwrap()
}

#[test]
fn saving_active_publishing_targets_does_not_change_portable_bytes() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path().join("SceneStudio");
    let studio = Studio::new(&root).unwrap();
    let export = |desk: &Studio, name: &str| {
        let path = temp.path().join(name);
        let room = Outgoing::studio(desk).unwrap();
        let single = path.with_extension("orange-scene");
        room.store
            .export_scene(&room.header.deck.scenes[0], &single)
            .unwrap();
        room.export(&path, true, &RUN).unwrap();
        (fs::read(path).unwrap(), fs::read(single).unwrap())
    };
    let before = export(&studio, "before");
    #[cfg(windows)]
    let studio = {
        let mut studio = studio;
        studio
            .production
            .save_test_target_for_export(&mut studio.editor);
        assert!(root.join("publish-targets.dpapi").is_file());
        studio
    };
    fs::write(root.join("publish-targets.keychain"), [93u8; 32]).unwrap();
    let after = export(&studio, "after");
    assert!(before == after);
}

#[test]
fn handoff_is_available_before_recording_and_skips_hardware_and_unknown_roles() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path().join("SceneStudio");
    let mut studio = Studio::new(&root).unwrap();
    let ctx = egui::Context::default();
    crate::scene_studio::tests::interact(&ctx, &mut studio, &["房间移交"], "导出当前房间");
    assert!(!studio.can_switch() && !studio.production.busy());
    let mut header = fixture_header(tmp.path());
    assert!(header.validate().is_err());
    header.portable(false);
    header.validate().unwrap();
    header.actors.insert("f".repeat(64));
    assert!(header.validate().is_err());
    header.actors.clear();
    header.presenter.preferred_actor = Some("../folder".into());
    assert!(header.validate().is_err());
}

pub(crate) use playlist::move_to as move_playlist;
