//! A small, editable product presentation using only native scene layers.
use super::*;
use orange_program::{
    rundown::{Kind, Segment},
    scene::{
        Rect,
        card::{Accent, Spec},
    },
};

type Box2 = [u16; 4];
type Rgb = [u8; 3];
const INK: Rgb = [20, 56, 65];
const PAPER: Rgb = [254, 248, 232];

fn layer(scene: &mut Scene, input: Input, wide: Box2, tall: Box2, radius: u8) -> Result<()> {
    scene.add(input)?;
    let layer = scene.layers.last_mut().ok_or("缺少图层")?;
    for (layout, [x, y, w, h]) in [(&mut layer.landscape, wide), (&mut layer.portrait, tall)] {
        layout.bounds = Rect { x, y, w, h };
        layout.effects.radius = radius;
    }
    Ok(())
}

fn picture(id: u32, title: &str, detail: &str, background: Rgb, disc: Rgb) -> Result<Scene> {
    let mut s = Scene::new(id, title.into());
    s.background = background;
    let ink = if background == INK { PAPER } else { INK };
    let accent = if background == INK {
        [255, 190, 112]
    } else {
        [182, 65, 29]
    };
    // The circle, handle and cylinder retain their proportions when the
    // copy moves above the artwork in portrait. Leave the lower card clear.
    for (rgb, wide, tall, corner) in [
        (disc, [552, 112, 340, 604], [198, 345, 604, 340], 50),
        (INK, [600, 613, 237, 31], [279, 625, 422, 17], 50),
        ([35, 92, 97], [760, 331, 97, 182], [567, 468, 172, 102], 45),
        (disc, [766, 366, 70, 114], [578, 488, 124, 64], 45),
        (
            [34, 111, 119],
            [608, 257, 184, 359],
            [293, 427, 327, 202],
            21,
        ),
        (
            [83, 175, 173],
            [608, 257, 171, 340],
            [293, 427, 304, 191],
            20,
        ),
        (
            [190, 233, 212],
            [608, 237, 184, 77],
            [293, 416, 327, 43],
            50,
        ),
        ([29, 76, 86], [618, 251, 164, 48], [311, 424, 292, 27], 50),
        ([177, 228, 209], [625, 348, 10, 158], [323, 478, 18, 89], 50),
    ] {
        layer(&mut s, Input::Solid { rgb }, wide, tall, corner)?;
    }
    for (text, rgb, size, wide, tall) in [
        (
            format!("ORANGE   /   0{id}"),
            accent,
            38,
            [84, 181, 398, 76],
            [108, 51, 764, 55],
        ),
        (
            title.to_owned(),
            ink,
            112,
            [80, 274, 440, 198],
            [104, 110, 816, 108],
        ),
        (
            detail.to_owned(),
            ink,
            43,
            [84, 490, 430, 95],
            [108, 227, 797, 60],
        ),
    ] {
        layer(&mut s, Input::Text { text, rgb, size }, wide, tall, 0)?;
    }
    Ok(s)
}

pub(super) fn build() -> Result<Header> {
    let mut deck = Deck::default();
    deck.create(false)?;
    deck.selected = 1;
    deck.scenes = vec![
        picture(
            1,
            "雾青水杯",
            "今日示例   /   桌面好物",
            PAPER,
            [255, 180, 112],
        )?,
        picture(2, "350 mL", "容量展示   /   雾青色", INK, [238, 219, 177])?,
        picture(
            3,
            "选个颜色",
            "观众问答   /   留言时间",
            [218, 242, 228],
            [255, 203, 148],
        )?,
    ];
    let cards = CardDeck {
        cards: [
            ("今日示例", "这是一只虚构的演示水杯。", Accent::Orange),
            ("看看细节", "杯身是雾青色，容量为 350 毫升。", Accent::Jade),
            ("聊一聊", "你想给这只杯子换个什么颜色？", Accent::Blue),
        ]
        .into_iter()
        .map(|(title, text, accent)| Spec {
            title: title.into(),
            text: text.into(),
            accent,
            seconds: 6,
            ..Default::default()
        })
        .collect(),
        ..Default::default()
    };
    let playlist = Preset::linked_starter(&deck.scenes, &cards)?;
    let mut presenter = Plan {
        opening: "欢迎来到今天的桌面好物演示。我们先看看这只雾青色水杯。".into(),
        ..Default::default()
    };
    presenter.sheet.materials.import_csv(include_bytes!(
        "../../../../../../assets/templates/room-materials.csv"
    ))?;
    presenter.sheet.items = [
        (
            Kind::Product,
            "容量展示",
            "示例杯容量是三百五十毫升。你平时喜欢用多大的杯子？",
        ),
        (
            Kind::Interaction,
            "观众问答",
            "如果可以再选一个颜色，你会选什么？我来读几条大家的留言。",
        ),
    ]
    .into_iter()
    .map(|(kind, title, text)| Segment {
        title: title.into(),
        text: text.into(),
        kind,
        gestures: vec![],
    })
    .collect();
    Ok(Header {
        title: Example::Product.label().into(),
        deck,
        presenter,
        video: Profile::default(),
        actors: Default::default(),
        playlist: Some(playlist),
        cards: Some(cards),
    })
}
