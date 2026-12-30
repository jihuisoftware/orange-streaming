//! Second handoff next to the unchanged ORROOM01 fixture. Both packages
//! contain the same deck, presenter, media, actors and video settings.
use super::*;

fn list(deck: &Deck, edited: bool) -> Preset {
    assert_eq!(deck.selected, 4);
    if edited {
        Preset::fixture(&deck.scenes, &[2, 4, 2, 1], 3)
    } else {
        Preset::fixture(&deck.scenes, &[1, 2, 1, 4], 2)
    }
}

fn open(profile: &Path, source: &Path) -> Studio {
    let root = profile.join("SceneStudio");
    let first = Studio::new(&root).unwrap();
    let incoming = Incoming::preview(source.to_owned()).unwrap();
    assert_eq!(incoming.install(&root, &RUN).unwrap(), 2);
    assert_eq!(first.rooms.id, 1);
    drop(first);
    let studio = Studio::in_room(&root, 2).unwrap();
    assert!(!studio.production.busy());
    assert!(studio.editor.programme_host().is_none());
    assert!(
        studio
            .editor
            .saved_scenes()
            .iter()
            .all(|scene| scene.bindings().is_empty())
    );
    studio
}

fn check(studio: &Studio, edited: bool) {
    let outgoing = Outgoing::studio(studio).unwrap();
    let deck = &outgoing.header.deck;
    let expected = list(deck, edited);
    assert_eq!(
        studio.production.playlist_copy(&deck.scenes).unwrap(),
        expected
    );
    assert_eq!(outgoing.header.playlist.as_ref(), Some(&expected));
    assert!(outgoing.playlist_note.is_none());
    assert!(!studio.production.unsaved_playlist());
    assert!(outgoing.header.video.encoder.is_none());
    assert_eq!(outgoing.header.presenter.confirm_voice.len(), 1);
    assert!(
        outgoing
            .header
            .presenter
            .sheet
            .presenters
            .values()
            .all(|p| p.voice.id.is_empty())
    );
    assert_eq!(
        deck.scenes[3]
            .layers
            .iter()
            .filter(|l| l.needs_capture())
            .count(),
        1
    );
    assert!(deck.scenes[3].bindings().is_empty());
    assert!(!studio.production.busy());
}

fn make(legacy: &Path, out: &Path) {
    let folder = tempfile::tempdir().unwrap();
    let mut studio = open(folder.path(), legacy);
    let deck = Draft::read(&studio.draft.path).unwrap();
    assert!(Outgoing::studio(&studio).unwrap().header.playlist.is_none());
    studio
        .production
        .store_playlist(list(&deck, false), &deck.scenes)
        .unwrap();
    drop(studio);
    let studio = Studio::in_room(&folder.path().join("SceneStudio"), 2).unwrap();
    check(&studio, false);
    Outgoing::studio(&studio)
        .unwrap()
        .export(out, true, &RUN)
        .unwrap();
    assert_eq!(&fs::read(out).unwrap()[..8], WITH_PLAYLIST);
}

fn receive_list(path: &Path, back: Option<&Path>, edits: bool) -> Value {
    let folder = tempfile::tempdir().unwrap();
    let raw = fs::read(path).unwrap();
    assert_eq!(&raw[..8], WITH_PLAYLIST);
    no_native_data(&raw);
    for marker in [
        VOICE,
        ENCODER,
        PRIVATE,
        "publish-targets.dpapi",
        "clipboard-secret",
    ] {
        assert!(!raw.windows(marker.len()).any(|s| s == marker.as_bytes()));
    }
    let root = folder.path().join("SceneStudio");
    let mut studio = open(folder.path(), path);
    check(&studio, edits);
    let saved = studio
        .production
        .playlist_copy(&studio.editor.saved_scenes())
        .unwrap();
    if let Some(out) = back {
        let mut header = Outgoing::studio(&studio).unwrap().header;
        edited(&mut header);
        studio.draft.save(&header.deck).unwrap();
        header
            .presenter
            .save(&root.join("rooms/2/presenter.json"))
            .unwrap();
        drop(studio);
        studio = Studio::in_room(&root, 2).unwrap();
        let stale = Outgoing::studio(&studio).unwrap();
        assert!(stale.header.playlist.is_none() && stale.playlist_note.is_some());
        let scenes = studio.editor.saved_scenes();
        studio
            .production
            .store_playlist(list(&header.deck, true), &scenes)
            .unwrap();
        drop(studio);
        studio = Studio::in_room(&root, 2).unwrap();
        check(&studio, true);
        Outgoing::studio(&studio)
            .unwrap()
            .export(out, true, &RUN)
            .unwrap();
    }
    json!({"entries":saved.len(),"rounds":saved.rounds(),"sha256":format!("{:x}",Sha256::digest(&raw)),
        "bytes":raw.len(),"bindings":0,"output_started":studio.production.busy(),"room_reopened":true})
}

pub(super) fn exchange(stage: &str, dir: &Path) -> Value {
    let path = dir.join("playlist.orange-room");
    let input = || {
        PathBuf::from(std::env::var_os("ORANGE_ROOM_IN").unwrap())
            .with_file_name("playlist.orange-room")
    };
    match stage {
        "send" => {
            make(&dir.join(FILE), &path);
            receive_list(&path, None, false)
        }
        "edit" => receive_list(&input(), Some(&path), false),
        "verify" => receive_list(&input(), None, true),
        _ => panic!("bad stage"),
    }
}

#[test]
fn card_deck_is_opt_in_and_validated_for_rooms_with_or_without_a_playlist() {
    let tmp = tempfile::tempdir().unwrap();
    let base = tmp.path().join("base.orange-room");
    original(tmp.path()).export(&base, true, &RUN).unwrap();
    let folder = tempfile::tempdir().unwrap();
    let source = open(folder.path(), &base);
    let fixture =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../assets/templates/PetStreet.orange-cards");
    let mut deck = cards::read(&fixture).unwrap();
    deck.cards[0].title = "Private title".into();
    let room_path = source.rooms.root.join("rooms/2");
    cards::install(&deck, &room_path).unwrap();
    let mut dialog = Panel {
        include_cards: true,
        ..Default::default()
    };
    dialog.export_selection(Outgoing::studio(&source));
    assert!(!dialog.include_cards);
    let outgoing = dialog.outgoing.take().unwrap();
    assert!(outgoing.header.cards.is_none());
    assert_eq!(outgoing.available_cards.as_ref(), Some(&deck));
    let old = tmp.path().join("legacy.orange-room");
    outgoing.export(&old, true, &RUN).unwrap();
    assert_eq!(fs::read(&old).unwrap(), fs::read(&base).unwrap());

    for include_playlist in [false, true] {
        let mut outgoing = Outgoing::studio(&source).unwrap();
        outgoing.header.cards = outgoing.available_cards.take();
        if include_playlist {
            outgoing.header.playlist = Some(list(&outgoing.header.deck, false));
        }
        let file = tmp
            .path()
            .join(format!("with-cards-{include_playlist}.orange-room"));
        outgoing.export(&file, true, &RUN).unwrap();
        let bytes = fs::read(&file).unwrap();
        assert_eq!(&bytes[..8], WITH_CARDS);
        let dest = tempfile::tempdir().unwrap();
        let created = open(dest.path(), &file);
        assert!(!created.production.unsaved_cards() && !created.production.busy());
        let reexport = Outgoing::studio(&created).unwrap();
        assert_eq!(reexport.available_cards, Some(deck.clone()));
        assert!(reexport.header.cards.is_none());
        assert_eq!(reexport.header.playlist.is_some(), include_playlist);

        let mut wrong = bytes.clone();
        wrong[..8].copy_from_slice(if include_playlist {
            WITH_PLAYLIST
        } else {
            MAGIC
        });
        fs::write(&file, &wrong).unwrap();
        assert!(Incoming::preview(file.clone()).is_err());
        let size = u32::from_le_bytes(bytes[8..12].try_into().unwrap()) as usize;
        let raw: Value = serde_json::from_slice(&bytes[12..12 + size]).unwrap();
        for patch in [0, 1, 2, 3] {
            let mut manifest = raw.clone();
            match patch {
                0 => {
                    manifest.as_object_mut().unwrap().remove("cards");
                }
                1 => manifest["cards"] = Value::Null,
                2 => manifest["cards"]["cards"][0]["origin"] = json!({"target":1,"connection":4}),
                _ => manifest["cards"]["cards"][0]["seconds"] = json!(0),
            }
            let data = serde_json::to_vec(&manifest).unwrap();
            let mut package = WITH_CARDS.to_vec();
            put(&mut package, &data, MAX_HEADER).unwrap();
            package.extend_from_slice(&Sha256::digest(&data));
            package.extend_from_slice(&bytes[12 + size + 32..]);
            fs::write(&file, package).unwrap();
            assert!(Incoming::preview(file.clone()).is_err());
        }
    }
}

#[test]
fn playlist_fade_survives_room_handoff_without_saving_permissions() {
    let files = tempfile::tempdir().unwrap();
    let base = files.path().join("base.orange-room");
    original(files.path()).export(&base, true, &RUN).unwrap();
    let sender = tempfile::tempdir().unwrap();
    let mut studio = open(sender.path(), &base);
    let scenes = studio.editor.saved_scenes();
    let settings = Preset::playback(
        &scenes,
        &[json!({
            "id":scenes[0].id,"hold":{"kind":"seconds","seconds":2},
            "transition":{"effect":"cut","duration_ms":0},
            "media_fade":{"fade_ms":650,"targets":{"monitor":25,"stream":0}}
        })],
    );
    assert_eq!(settings.minimum_with_cards(), "0.2.152");
    studio
        .production
        .store_playlist(settings.clone(), &scenes)
        .unwrap();
    let file = files.path().join("audio.orange-room");
    Outgoing::studio(&studio)
        .unwrap()
        .export(&file, true, &RUN)
        .unwrap();
    let data = fs::read(&file).unwrap();
    assert!(data.starts_with(WITH_PLAYLIST));
    assert!(
        !data
            .windows(b"fade_revision".len())
            .any(|v| v == b"fade_revision")
    );
    let receiver = tempfile::tempdir().unwrap();
    let imported = open(receiver.path(), &file);
    assert_eq!(
        imported
            .production
            .playlist_copy(&imported.editor.saved_scenes())
            .unwrap(),
        settings
    );
    assert!(!imported.production.busy());
}

#[test]
fn operator_handoff_keeps_the_hold_and_drops_run_specific_state() {
    let files = tempfile::tempdir().unwrap();
    let base = files.path().join("base.orange-room");
    original(files.path()).export(&base, true, &RUN).unwrap();
    let sender = tempfile::tempdir().unwrap();
    let mut studio = open(sender.path(), &base);
    let scenes = studio.editor.saved_scenes();
    let list = Preset::playback(
        &scenes,
        &[json!({
            "id":scenes[0].id,"hold":{"kind":"operator"},
            "transition":{"effect":"cut","duration_ms":0},
            "media_fade":{"fade_ms":500,"targets":{"monitor":75,"stream":0}}
        })],
    );
    assert_eq!(list.minimum_with_cards(), "0.2.181");
    studio
        .production
        .store_playlist(list.clone(), &scenes)
        .unwrap();
    let path = files.path().join("operator.orange-room");
    Outgoing::studio(&studio)
        .unwrap()
        .export(&path, true, &RUN)
        .unwrap();
    let receiver = tempfile::tempdir().unwrap();
    let imported = open(receiver.path(), &path);
    assert_eq!(
        imported
            .production
            .playlist_copy(&imported.editor.saved_scenes())
            .unwrap(),
        list
    );
    assert!(!imported.production.busy());
    let bytes = fs::read(path).unwrap();
    for field in [
        "awaiting_operator",
        "finish_after",
        "start_at",
        "fade_revision",
    ] {
        assert!(!bytes.windows(field.len()).any(|b| b == field.as_bytes()));
    }
}

#[test]
fn new_effects_survive_room_handoff_without_changing_the_original_format() {
    use orange_program::scene::transition::{Effect, Transition};
    let files = tempfile::tempdir().unwrap();
    let base = files.path().join("base.orange-room");
    original(files.path()).export(&base, true, &RUN).unwrap();
    let sender = tempfile::tempdir().unwrap();
    let mut studio = open(sender.path(), &base);
    let scenes = studio.editor.saved_scenes();
    let steps = Effect::ALL
        .into_iter()
        .enumerate()
        .map(|(i, effect)| {
            json!({
                "id":scenes[i%scenes.len()].id,
                "hold":{"kind":"seconds","seconds":2},
                "transition":Transition{effect,duration_ms:if effect==Effect::Cut{0}else{520}}
            })
        })
        .collect::<Vec<_>>();
    let list = Preset::playback(&scenes, &steps);
    assert_eq!(list.minimum_room_reader(), "0.2.183");
    assert_eq!(list.minimum_with_cards(), "0.2.183");
    assert_eq!(
        Preset::playback(&scenes, &steps[..28]).minimum_room_reader(),
        "0.2.175"
    );
    assert_eq!(
        Preset::playback(&scenes, &steps[..16]).minimum_room_reader(),
        "0.2.101"
    );
    assert_eq!(
        Preset::fixture(&scenes, &[1, 2], 1).minimum_room_reader(),
        "0.2.98"
    );
    studio
        .production
        .store_playlist(list.clone(), &scenes)
        .unwrap();
    let with = files.path().join("motion.orange-room");
    Outgoing::studio(&studio)
        .unwrap()
        .export(&with, true, &RUN)
        .unwrap();
    let next = tempfile::tempdir().unwrap();
    let imported = open(next.path(), &with);
    assert_eq!(
        imported
            .production
            .playlist_copy(&imported.editor.saved_scenes())
            .unwrap(),
        list
    );
    let mut export = Outgoing::studio(&studio).unwrap();
    export.header.playlist = None;
    let old = files.path().join("legacy.orange-room");
    export.export(&old, true, &RUN).unwrap();
    assert_eq!(fs::read(old).unwrap(), fs::read(base).unwrap());
}

#[test]
fn portable_playlist_round_trip_and_legacy_compatibility() {
    let tmp = tempfile::tempdir().unwrap();
    let original_file = tmp.path().join(FILE);
    original(tmp.path())
        .export(&original_file, true, &RUN)
        .unwrap();
    let a = tmp.path().join("a.orange-room");
    let b = tmp.path().join("b.orange-room");
    make(&original_file, &a);
    let first = receive_list(&a, Some(&b), false);
    let second = receive_list(&b, None, true);
    assert_eq!(first["rounds"], 2);
    assert_eq!(second["rounds"], 3);
    assert_ne!(first["sha256"], second["sha256"]);
    let target = tempfile::tempdir().unwrap();
    let desk = open(target.path(), &a);
    let mut export = Outgoing::studio(&desk).unwrap();
    export.header.playlist = None;
    let legacy = tmp.path().join("v1.orange-room");
    export.export(&legacy, true, &RUN).unwrap();
    assert_eq!(fs::read(legacy).unwrap(), fs::read(original_file).unwrap());
    check(&desk, false);
}

#[test]
fn altered_playlist_manifest_is_rejected_even_after_recomputing_its_checksum() {
    let tmp = tempfile::tempdir().unwrap();
    let path = tmp.path().join("playlist.orange-room");
    let mut source = original(tmp.path());
    source.header.playlist = Some(list(&source.header.deck, false));
    source.export(&path, true, &RUN).unwrap();
    let valid = fs::read(&path).unwrap();
    let len = u32::from_le_bytes(valid[8..12].try_into().unwrap()) as usize;
    let header: Value = serde_json::from_slice(&valid[12..12 + len]).unwrap();
    let write = |magic: &[u8; 8], v: &Value| {
        let data = serde_json::to_vec(v).unwrap();
        let mut package = magic.to_vec();
        put(&mut package, &data, MAX_HEADER).unwrap();
        package.extend_from_slice(&Sha256::digest(&data));
        package.extend_from_slice(&valid[12 + len + 32..]);
        fs::write(&path, &package).unwrap();
    };
    for (field, bad) in [
        ("/playlist/items/0/entry/id", json!(99)),
        ("/playlist/items/0/scene_sha256", json!("b".repeat(64))),
        ("/playlist/items/1/entry/transition/duration_ms", json!(777)),
        (
            "/playlist/items/0/entry/hold",
            json!({"kind":"media_end","layer":1}),
        ),
        ("/playlist/rounds", json!(1000)),
        ("/playlist/items", json!([])),
        ("/playlist", Value::Null),
    ] {
        let mut wrong = header.clone();
        *wrong.pointer_mut(field).unwrap() = bad;
        write(WITH_PLAYLIST, &wrong);
        assert!(Incoming::preview(path.clone()).is_err(), "{field}");
    }
    let mut injected = header.clone();
    injected["playlist"]["items"][0]["captures"] = json!({"secret":"not permitted"});
    write(WITH_PLAYLIST, &injected);
    assert!(Incoming::preview(path.clone()).is_err());
    write(MAGIC, &header);
    assert!(Incoming::preview(path.clone()).is_err());
    let mut no_list = header.clone();
    no_list.as_object_mut().unwrap().remove("playlist");
    write(WITH_PLAYLIST, &no_list);
    assert!(Incoming::preview(path.clone()).is_err());
    fs::write(&path, &valid).unwrap();
    let selected = Incoming::preview(path.clone()).unwrap();
    let mut altered = header;
    altered["playlist"]["rounds"] = json!(3);
    write(WITH_PLAYLIST, &altered);
    assert_eq!(fs::metadata(&path).unwrap().len(), selected.size);
    let root = tmp.path().join("receiver");
    let _desk = Studio::new(&root).unwrap();
    assert!(selected.install(&root, &RUN).is_err());
    assert_eq!(rooms::Catalog::read(&root).unwrap().ids().count(), 1);
    assert!(!root.join("rooms/2").exists());
}

// Build and export from a real locked studio draft. Open the received
// room through the normal catalog before allowing profile backup.
pub(crate) fn move_to(
    source: &Path,
    destination: &Path,
    deck: &Deck,
    order: Preset,
    rate: Rate,
    packet: &Path,
) -> i64 {
    let desk = Studio::new(source).unwrap();
    desk.draft.save(deck).unwrap();
    drop(desk);
    let mut desk = Studio::new(source).unwrap();
    let video = Profile {
        rate,
        ..Default::default()
    };
    production::save_video(&source.join("video.json"), &video).unwrap();
    desk.production
        .store_playlist(order.clone(), &deck.scenes)
        .unwrap();
    drop(desk);
    let desk = Studio::new(source).unwrap();
    let outgoing = Outgoing::studio(&desk).unwrap();
    assert_eq!(outgoing.header.video, video);
    assert_eq!(outgoing.header.playlist.as_ref(), Some(&order));
    outgoing.export(packet, false, &RUN).unwrap();
    assert_eq!(&fs::read(packet).unwrap()[..8], WITH_PLAYLIST);
    let initial = Studio::new(destination).unwrap();
    let mut incoming = Incoming::preview(packet.to_owned()).unwrap();
    incoming.name = format!("移交回放 {} 帧", rate.fps());
    let id = incoming.install(destination, &RUN).unwrap();
    let imported = Studio::in_room(destination, id).unwrap();
    assert_eq!(initial.rooms.id, 1);
    assert!(!imported.production.busy() && !imported.production.unsaved_playlist());
    assert_eq!(
        imported
            .production
            .playlist_copy(&imported.editor.saved_scenes())
            .unwrap(),
        order
    );
    assert_eq!(imported.editor.saved_scenes(), deck.scenes);
    id
}
