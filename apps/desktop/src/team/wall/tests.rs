//! An actual team desk on a temporary service. Use the same widgets,
//! authenticated requests and decoded textures as an operator.
use super::*;
use crate::team::{call, endpoint};
use orange_program::team::Reply;
use std::{collections::HashMap, path::PathBuf, thread};

struct Desk {
    base: String,
    token: String,
    workspace: Workspace,
    wall: Panel,
    ctx: egui::Context,
    colours: HashMap<egui::TextureId, [u8; 3]>,
    denied: bool,
}
impl Desk {
    fn open() -> Self {
        let base = std::env::var("ORANGE_TEST_TEAM_BASE").unwrap();
        let token = std::env::var("ORANGE_TEST_TEAM_MEMBER").unwrap();
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        let Reply::Workspace(workspace) = rt
            .block_on(call(
                endpoint(&base).unwrap(),
                token.clone(),
                orange_program::team::Action::Workspace,
            ))
            .unwrap()
        else {
            panic!("wrong team reply")
        };
        let ctx = egui::Context::default();
        ctx.style_mut(|s| s.animation_time = 0.);
        Self {
            base,
            token,
            workspace,
            wall: Default::default(),
            ctx,
            colours: HashMap::new(),
            denied: false,
        }
    }
    fn draw(&mut self, events: Vec<egui::Event>) -> egui::FullOutput {
        let out = self.ctx.run(
            egui::RawInput {
                events,
                focused: true,
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(1400., 1260.),
                )),
                ..Default::default()
            },
            |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    self.denied |= self.wall.show(ui, &self.workspace, &self.base, &self.token);
                });
            },
        );
        for (id, update) in &out.textures_delta.set {
            let egui::ImageData::Color(image) = &update.image;
            if matches!(image.size, [320, 180] | [180, 320]) {
                let c = image.pixels[0];
                self.colours.insert(*id, [c.r(), c.g(), c.b()]);
            }
        }
        out
    }
    fn click(&mut self, label: &str) {
        let until = Instant::now() + Duration::from_secs(8);
        let point = loop {
            self.draw(vec![]);
            let out = self.draw(vec![]);
            if let Some(pt) = out.shapes.iter().find_map(|s| {
                if let egui::Shape::Text(t) = &s.shape
                    && t.galley.job.text == label
                {
                    let rect = t.visual_bounding_rect().intersect(s.clip_rect);
                    if rect.is_positive() {
                        return Some(rect.center());
                    }
                }
                None
            }) {
                break pt;
            }
            assert!(
                Instant::now() < until,
                "missing {label} {}",
                self.wall.error
            );
            thread::sleep(Duration::from_millis(25));
        };
        let button = |pressed| egui::Event::PointerButton {
            pos: point,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: Default::default(),
        };
        self.draw(vec![egui::Event::PointerMoved(point), button(true)]);
        self.draw(vec![button(false)]);
    }
    fn wait(&mut self, condition: impl Fn(&Desk) -> bool) {
        let until = Instant::now() + Duration::from_secs(40);
        loop {
            self.draw(vec![]);
            if condition(self) {
                break;
            }
            assert!(
                Instant::now() < until,
                "wall {} denied {} frames {} state {:?}",
                self.wall.error,
                self.denied,
                self.wall.frames.len(),
                self.wall.current.as_ref().map(|(p, _)| p
                    .items
                    .iter()
                    .map(|i| (
                        i.show,
                        i.generation,
                        i.picture,
                        i.state,
                        i.sending,
                        i.controls.is_some()
                    ))
                    .collect::<Vec<_>>())
            );
            thread::sleep(Duration::from_millis(45));
        }
    }
    fn fresh_pair(&self, generation: i32, first: Picture) -> bool {
        let Some((page, _)) = &self.wall.current else {
            return false;
        };
        if self.wall.frames.len() != 4
            || page.items.len() != 2
            || page.more
            || !self.wall.pending.is_empty()
        {
            return false;
        }
        for (i, item) in page.items.iter().enumerate() {
            let expected = if i == 0 { first } else { Picture::Primary };
            if item.generation != if i == 0 { generation } else { 1 }
                || item.state != State::Live
                || item.picture != Some(expected)
                || item.sending != 2
                || item.destinations != 2
                || item.retrying != 0
                || item.controls.is_some() == (self.workspace.member.role == Role::Viewer)
            {
                return false;
            }
            for canvas in [Canvas::Landscape, Canvas::Portrait] {
                let Some(frame) = self.wall.frames.get(&(item.show, item.generation, canvas))
                else {
                    return false;
                };
                let [r, g, b] = self.colours[&frame.texture.id()];
                if !(if i == 1 {
                    g > 135 && r < 70 && b < 80
                } else if first == Picture::Primary {
                    r > 145 && g < 70 && b < 80
                } else {
                    r < 95 && g < 95 && b < 95
                }) {
                    return false;
                }
            }
        }
        true
    }
}

#[test]
#[ignore = "isolated team HTTP service and two live programmes"]
fn native_team_wall_operator_switch_and_restore() {
    let mut d = Desk::open();
    assert_eq!(d.workspace.member.role, Role::Operator);
    d.click("开启团队多房间监看");
    d.wait(|d| d.fresh_pair(1, Picture::Primary));
    d.click("切到静音暂停画面");
    assert_eq!(d.wall.frames.len(), 2);
    d.wait(|d| d.fresh_pair(1, Picture::Slate));
    d.click("恢复主场景…");
    d.click("取消恢复");
    assert!(d.wall.restore.is_none());
    let held = Instant::now();
    d.wait(|d| d.fresh_pair(1, Picture::Slate) && held.elapsed() > Duration::from_millis(1000));
    d.click("恢复主场景…");
    d.click("从静音淡入");
    d.click("100%");
    d.click("1 秒");
    d.click("确认恢复主场景");
    d.wait(|d| d.fresh_pair(1, Picture::Primary));
    let page = &d.wall.current.as_ref().unwrap().0;
    assert_eq!(page.items[0].controls.unwrap().scene.revision, 2);
    assert_eq!(page.items[1].controls.unwrap().scene.revision, 0);
    d.click("开启团队多房间监看");
    assert!(d.wall.worker.is_none() && d.wall.frames.is_empty() && d.wall.current.is_none());
}
#[test]
#[ignore = "isolated team service, node transfer and membership revocation"]
fn native_team_wall_viewer_tracks_transfer_and_revocation() {
    let dir = PathBuf::from(std::env::var_os("ORANGE_TEAM_WALL_SYNC").unwrap());
    let mut d = Desk::open();
    assert_eq!(d.workspace.member.role, Role::Viewer);
    d.click("开启团队多房间监看");
    d.wait(|d| d.fresh_pair(1, Picture::Primary));
    let first = d.wall.current.as_ref().unwrap().0.items[0].show;
    let out = d.draw(vec![]);
    assert!(!out.shapes.iter().any(
        |s| matches!(&s.shape,egui::Shape::Text(t) if t.galley.job.text.contains("切到静音"))
    ));
    std::fs::write(dir.join("viewer-ready"), "ready").unwrap();
    d.wait(|d| d.fresh_pair(2, Picture::Slate));
    assert!(
        d.wall
            .frames
            .keys()
            .all(|(show, generation, _)| *show != first || *generation == 2)
    );
    std::fs::write(dir.join("viewer-migrated"), "ready").unwrap();
    d.wait(|d| d.denied);
    assert!(d.wall.frames.is_empty() && d.wall.current.is_none());
}

fn frame_page(sample: i64, age: i64) -> Page {
    use orange_program::team::Preview;
    Page {
        team: 2,
        member: 4,
        role: Role::Viewer,
        after: 0,
        more: false,
        items: vec![Item {
            show: 5,
            room: 10,
            generation: 1,
            title: "demo".into(),
            ends_utc: String::new(),
            picture: Some(Picture::Primary),
            state: State::Live,
            destinations: 1,
            sending: 1,
            retrying: 0,
            audio_alerts: 0,
            video_alerts: 0,
            controls: None,
            previews: vec![Preview {
                show: 5,
                generation: 1,
                canvas: Canvas::Landscape,
                sample_48k: Some(sample),
                age_ms: Some(age),
                jpeg: None,
            }],
        }],
    }
}
#[test]
fn multiview_never_extends_an_old_frame_or_keeps_it_on_transfer() {
    let mut wall = Panel::default();
    let ctx = egui::Context::default();
    let key = (5, 1, Canvas::Landscape);
    let image = || egui::ColorImage::filled([320, 180], egui::Color32::GREEN);
    let apply = |wall: &mut Panel, page: Page, images, at| {
        wall.apply(
            Reading {
                page,
                images,
                began: at,
            },
            &ctx,
        )
    };
    let now = Instant::now();
    apply(
        &mut wall,
        frame_page(9600, 1000),
        BTreeMap::from([(key, image())]),
        now,
    );
    assert_eq!(wall.frames[&key].expires, now + Duration::from_secs(2));
    for data in [BTreeMap::new(), BTreeMap::from([(key, image())])] {
        apply(&mut wall, frame_page(9600, 1), data, Instant::now());
        assert_eq!(wall.frames[&key].expires, now + Duration::from_secs(2));
    }
    apply(
        &mut wall,
        frame_page(4800, 1),
        BTreeMap::from([(key, image())]),
        Instant::now(),
    );
    assert!(wall.frames.is_empty());
    apply(
        &mut wall,
        frame_page(19200, 1),
        BTreeMap::from([(key, image())]),
        Instant::now(),
    );
    let mut next = frame_page(19200, 1);
    next.items[0].generation = 2;
    next.items[0].previews[0].generation = 2;
    apply(&mut wall, next, BTreeMap::new(), Instant::now());
    assert!(wall.frames.is_empty());
    apply(
        &mut wall,
        frame_page(19200, 1),
        BTreeMap::from([(key, image())]),
        Instant::now() - TTL,
    );
    assert!(wall.current.is_none() && wall.frames.is_empty());
}
#[test]
fn multiview_invalidates_late_membership_and_page_responses() {
    let scope = Scope {
        team: 2,
        member: 4,
        role: Role::Viewer,
    };
    let request = Fetch {
        after: 0,
        cursors: vec![],
        began: Instant::now(),
    };
    for prior in [
        Scope { team: 3, ..scope },
        Scope { member: 7, ..scope },
        Scope {
            role: Role::Operator,
            ..scope
        },
    ] {
        assert!(Reading::decode(frame_page(5, 1), prior, &request).is_err());
    }
    let mut page = frame_page(6, 1);
    page.after = 1;
    assert!(Reading::decode(page, scope, &request).is_err());
    assert!(Reading::decode(frame_page(5, 1), scope, &request).is_ok());
}
