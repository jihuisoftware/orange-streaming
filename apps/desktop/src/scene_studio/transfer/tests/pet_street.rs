//! Reproducible static starter room. The original square PNG is embedded
//! once. Each scene applies independent landscape and portrait crops.
use super::*;
use orange_program::scene::{Rect, Scene};

fn template(file: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../assets/templates")
        .join(file)
}

pub(crate) fn install_pet_street(root: &Path) -> (i64, Deck) {
    drop(Studio::new(root).unwrap());
    let preview = Incoming::preview(template("PetStreet.orange-room")).unwrap();
    let deck = preview.header.deck.clone();
    let id = preview.install(root, &RUN).unwrap();
    (id, deck)
}

fn layouts(digest: &str) -> Deck {
    let mut deck = Deck::default();
    deck.create(false).unwrap();
    deck.create(false).unwrap();
    deck.selected = 1;
    let crop = |[x, y, w, h]: [u16; 4]| Rect { x, y, w, h };
    let views = [
        ("花店门口", [0, 30, 1000, 562], [81, 0, 327, 582]),
        ("等球的小狗", [0, 360, 1000, 562], [18, 110, 500, 889]),
        ("花篮旁的小兔", [430, 458, 570, 321], [615, 300, 385, 685]),
        ("街角的告别", [350, 0, 650, 366], [438, 0, 562, 1000]),
    ];
    for (scene, (name, wide, tall)) in deck.scenes.iter_mut().zip(views) {
        *scene = Scene::new(scene.id, name.into());
        scene
            .add(Input::Image {
                digest: digest.to_owned(),
                stretch: true,
            })
            .unwrap();
        scene.layers[0].landscape.crop = crop(wide);
        scene.layers[0].portrait.crop = crop(tall);
    }
    deck.validate().unwrap();
    deck
}

fn build(store: ImageStore, digest: &str, profile: &Path) -> Outgoing {
    let deck = layouts(digest);
    let cards = cards::read(&template("PetStreet.orange-cards")).unwrap();
    let playlist = Preset::linked_example(&deck.scenes, &cards);
    Outgoing {
        header: Header {
            title: "宠物街 · 午后散步".into(),
            deck,
            presenter: Plan::default(),
            video: Profile::default(),
            actors: Default::default(),
            playlist: Some(playlist),
            cards: Some(cards),
        },
        store,
        profile: profile.into(),
        selected: None,
        playlist_note: None,
        available_cards: None,
        card_note: None,
    }
}
const MASTER: &str = "9a8875121b5d0226f5258f9974859cfbd583440d40eaf5b963e71c6b08b17548";

#[test]
#[ignore = "build the example using the original master and a new output file"]
fn build_pet_street() {
    let art = PathBuf::from(std::env::var_os("ORANGE_PET_STREET_ART").unwrap());
    let out = PathBuf::from(std::env::var_os("ORANGE_ROOM_OUT").unwrap());
    let tmp = tempfile::tempdir().unwrap();
    let store = ImageStore::new(tmp.path());
    let digest = store.import_file(&art).unwrap();
    assert_eq!(digest, MASTER);
    build(store, &digest, tmp.path())
        .export(&out, false, &RUN)
        .unwrap();
}

#[test]
fn starter_room_imports_with_its_four_cues_and_requires_opt_in_to_export_text() {
    let package = template("PetStreet.orange-room");
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path().join("SceneStudio");
    drop(Studio::new(&root).unwrap());
    let incoming = Incoming::preview(package.clone()).unwrap();
    assert_eq!(incoming.header.deck, layouts(MASTER));
    assert_eq!(incoming.header.magic(), WITH_CARDS);
    assert_eq!(incoming.install(&root, &RUN).unwrap(), 2);
    let studio = Studio::in_room(&root, 2).unwrap();
    assert!(
        !studio.production.busy()
            && !studio.production.unsaved_playlist()
            && !studio.production.unsaved_cards()
    );
    let scenes = studio.editor.saved_scenes();
    let cards = cards::read(&root.join("rooms/2").join(cards::FILE)).unwrap();
    assert_eq!(
        studio.production.playlist_copy(&scenes).unwrap(),
        Preset::linked_example(&scenes, &cards)
    );
    let mut dialog = Panel::default();
    dialog.export_selection(Outgoing::studio(&studio));
    assert!(!dialog.include_cards && !dialog.include_playlist);
    let mut export = *dialog.outgoing.take().unwrap();
    assert!(
        export.header.cards.is_none() && export.header.playlist.as_ref().unwrap().needs_cards()
    );
    assert!(export.header.validate().is_err());
    export.header.cards = export.available_cards.take();
    export.header.validate().unwrap();
    export.header.cards.as_mut().unwrap().cards[0].text = "replacement".into();
    assert!(export.header.validate().is_err());
    let copy = tmp.path().join("copy.orange-room");
    build(ImageStore::new(&root), MASTER, tmp.path())
        .export(&copy, false, &RUN)
        .unwrap();
    assert_eq!(fs::read(copy).unwrap(), fs::read(package).unwrap());
}
