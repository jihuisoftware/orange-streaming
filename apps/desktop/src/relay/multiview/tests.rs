//! Real Windows room profiles and workers. Only loopback destinations and
//! generated solid colours and tones are used. No physical device is opened.
use super::*;
mod health;
mod privacy;
use crate::{
    production::tests::{finish, movies, path},
    relay::{
        Action, Manager, Scene,
        live_tests::{Session, click, local_scene},
        request,
    },
    room::RoomStore,
};
use orange_program::scene::{ImageStore, Input, media::Clip};
use serde_json::{Value, json};
use std::{path::Path, process::Command, thread};

fn endpoint(db: &mut RoomStore, name: &str) -> (i64, Manager) {
    let id = db.create(name).unwrap().id;
    db.select(id).unwrap();
    let [token, ingest_key] = db.relay_keys().unwrap();
    let (input, address) = db.ports().unwrap();
    (
        id,
        Manager {
            executable: path("ORANGE_TEST_MEDIA_WORKER"),
            input,
            address,
            token,
            ingest_key,
        },
    )
}
fn make_scene(dir: &Path, second: bool) -> Scene {
    let file = dir.join("private-tone.wav");
    let tone = if second {
        "sine=frequency=451:sample_rate=48000:duration=3.6"
    } else {
        "sine=frequency=737:sample_rate=48000:duration=3.6"
    };
    assert!(
        Command::new(path("FFMPEG_BIN").join("ffmpeg.exe"))
            .args([
                "-v",
                "error",
                "-nostdin",
                "-f",
                "lavfi",
                "-i",
                tone,
                "-c:a",
                "pcm_s16le",
                "-n"
            ])
            .arg(&file)
            .status()
            .unwrap()
            .success()
    );
    let store = ImageStore::new(&orange_sessions::user_data().unwrap());
    let mut clip = Clip::new(store.import_clip(&file).unwrap());
    clip.repeat = true;
    let mut s = Scene::new(1, "private-scene".into());
    s.background = if second { [12, 202, 28] } else { [214, 18, 21] };
    s.add(Input::Media { clip }).unwrap();
    s
}
fn through(r: &Session) -> u64 {
    r.snapshot().mix["input_mute"]["through_48k"]
        .as_u64()
        .unwrap()
}
fn origins(r: &Session) -> [u64; 2] {
    let raw = request(r.0.address, &r.0.token, json!({"command":"snapshot"}))
        .unwrap()
        .unwrap();
    [1, 2].map(|n| {
        raw["destinations"]
            .as_array()
            .unwrap()
            .iter()
            .find(|d| d["destination"] == format!("output-{n}"))
            .unwrap()["source_origin_ms"]
            .as_u64()
            .unwrap()
            * 48
    })
}
fn inspect(file: &Path, origin: u64, second: bool, range: [u64; 2]) -> Value {
    let extract = |args: &[&str]| {
        let data = Command::new(path("FFMPEG_BIN").join("ffmpeg.exe"))
            .args(["-v", "error", "-xerror", "-nostdin", "-i"])
            .arg(file)
            .args(args)
            .arg("-")
            .output()
            .unwrap();
        assert!(data.status.success());
        data.stdout
    };
    let raw = extract(&[
        "-an",
        "-vf",
        "scale=16:16:flags=area",
        "-fps_mode",
        "passthrough",
        "-pix_fmt",
        "rgb24",
        "-f",
        "rawvideo",
    ]);
    let frames = raw.as_chunks::<768>().0;
    let mut checked = [0usize; 3];
    let [cover, restore] = range;
    for (i, pic) in frames.iter().enumerate() {
        let sample = origin + i as u64 * 1920;
        let band = if sample + 7680 < cover {
            0
        } else if sample >= cover + 7680 && sample + 7680 < restore {
            1
        } else if sample >= restore + 7680 {
            2
        } else {
            continue;
        };
        let [r, g, b] = [pic[0], pic[1], pic[2]];
        if second {
            assert!(g > 135 && r < 65 && b < 80, "{i} green {r} {g} {b}");
        } else if band == 1 {
            assert!(r < 90 && g < 90 && b < 95, "{i} cover {r} {g} {b}");
        } else {
            assert!(r > 145 && g < 65 && b < 80, "{i} red {r} {g} {b}");
        }
        checked[band] += 1;
    }
    assert!(checked.iter().all(|n| *n > 12), "{checked:?}");
    let bytes = extract(&["-vn", "-ar", "48000", "-ac", "1", "-f", "s16le"]);
    let pcm = bytes.as_chunks::<2>().0;
    let peak = |from: u64, to: u64| {
        pcm[(from - origin) as usize..(to - origin) as usize]
            .iter()
            .map(|x| i16::from_le_bytes(*x).unsigned_abs())
            .max()
            .unwrap()
    };
    let end = origin + pcm.len() as u64;
    let peaks = [
        peak(origin + 9600, cover - 9600),
        peak(cover + 9600, restore - 9600),
        peak(restore + 9600, end - 9600),
    ];
    assert!(
        peaks[0] > 500
            && peaks[2] > 500
            && if second {
                peaks[1] > 500
            } else {
                peaks[1] <= 8
            },
        "{peaks:?}"
    );
    json!({"origin":origin,"frames":frames.len(),"checked":checked,"samples":pcm.len(),"peaks":peaks})
}
struct Screen {
    ctx: egui::Context,
    wall: Wall,
    rows: Vec<RunningRoom>,
    names: Vec<(i64, String)>,
    pixels: std::collections::HashMap<egui::TextureId, [u8; 3]>,
}
impl Screen {
    fn draw(&mut self, events: Vec<egui::Event>) -> (egui::FullOutput, Option<i64>) {
        let mut open = None;
        let out = self.ctx.run(
            egui::RawInput {
                focused: true,
                events,
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(1260., 1200.),
                )),
                ..Default::default()
            },
            |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    open = self.wall.show(ui, &self.names, &self.rows, true);
                });
            },
        );
        for (id, update) in &out.textures_delta.set {
            let egui::ImageData::Color(image) = &update.image;
            if matches!(image.size, [320, 180] | [180, 320]) {
                let c = image.pixels[0];
                self.pixels.insert(*id, [c.r(), c.g(), c.b()]);
            }
        }
        (out, open)
    }
    fn press(&mut self, label: &str) -> Option<i64> {
        click(label, |events| self.draw(events))
    }
    fn wait(&mut self, test: impl Fn(&Self) -> bool) {
        let until = Instant::now() + Duration::from_secs(15);
        loop {
            self.draw(vec![]);
            if test(self) {
                return;
            }
            assert!(
                Instant::now() < until,
                "tiles {:?}",
                self.wall
                    .tiles
                    .iter()
                    .map(|(k, t)| (
                        *k,
                        t.failure,
                        t.note,
                        t.action.is_some(),
                        t.view.as_ref().map(|v| (
                            v.report.source,
                            v.report.recording,
                            v.pictures.len(),
                            v.report.gate
                        ))
                    ))
                    .collect::<Vec<_>>()
            );
            thread::sleep(Duration::from_millis(50));
        }
    }
    fn ready(&self, id: i64, channel: Option<usize>) -> bool {
        let Some(view) = self.wall.tiles.get(&id).and_then(|t| t.view.as_ref()) else {
            return false;
        };
        let r = &view.report;
        r.scene == Some(1)
            && r.recording == Recording::Active
            && r.duration_ms > 0
            && r.outputs.len() == 2
            && r.outputs.iter().all(|d| d.sending(0))
            && r.gate
                .is_some_and(|g| g.active == channel.is_none() && !g.pending)
            && view.pictures.len() == 2
            && view.pictures.iter().all(|p| {
                let pixel = self.pixels[&p.texture.id()];
                match channel {
                    Some(i) => pixel[i] > 145 && pixel[(i + 1) % 3] < 80,
                    None => pixel.iter().all(|v| *v < 95),
                }
            })
    }
    fn gate_sample(&self, id: i64) -> u64 {
        self.wall.tiles[&id]
            .view
            .as_ref()
            .unwrap()
            .report
            .gate
            .unwrap()
            .sample_48k
            .unwrap()
    }
}

#[test]
#[ignore = "Windows DPAPI, packaged media worker, isolated profile and four loopback receivers"]
fn windows_wall_two_rooms_four_targets_cover_and_restore() {
    let home = path("ORANGE_OUTPUT_TEST_HOME");
    assert_eq!(home, path("LOCALAPPDATA"));
    let root = orange_sessions::user_data().unwrap();
    let mut db = RoomStore::open().unwrap();
    let (a, first) = endpoint(&mut db, "Red");
    let (b, second) = endpoint(&mut db, "Green");
    let left = home.join("left");
    let right = home.join("right");
    std::fs::create_dir(&left).unwrap();
    std::fs::create_dir(&right).unwrap();
    let red = make_scene(&left, false);
    let (mut one, mut outgoing_a, original_a) = local_scene(&first, &left, a, 1, red.clone(), true);
    let (mut two, mut outgoing_b, original_b) =
        local_scene(&second, &right, b, 1, make_scene(&right, true), true);
    let mut screen = Screen {
        ctx: egui::Context::default(),
        wall: Default::default(),
        rows: orange_sessions::running(&root).unwrap(),
        names: db.rooms().unwrap(),
        pixels: Default::default(),
    };
    screen.ctx.style_mut(|s| s.animation_time = 0.);
    assert_eq!(screen.rows.len(), 2);
    screen.draw(vec![]);
    assert!(screen.wall.tiles.is_empty());
    let read = |id, session: &str| {
        request(
            first.address,
            &first.token,
            json!({"command":"room_monitor","room_id":id,"session_id":session}),
        )
    };
    assert!(read(a, &two.1).is_err() && read(b, &one.1).is_err());
    let raw = read(a, &one.1).unwrap().unwrap().to_string();
    for marker in [
        "private-scene",
        "private-tone",
        "studio-check",
        "127.0.0.1",
        "control_token",
        "opening",
        "LOCALAPPDATA",
        &first.ingest_key,
        &first.token,
    ] {
        assert!(!raw.contains(marker));
    }
    screen.press("开启多房间监看");
    screen.wait(|s| s.ready(a, Some(0)) && s.ready(b, Some(1)));
    let origins_a = origins(&one);
    let origins_b = origins(&two);
    assert_eq!(screen.press("进入中控"), Some(a));
    screen.press("紧急遮挡");
    assert!(screen.wall.tiles[&a].view.is_none());
    screen.wait(|s| s.ready(a, None) && s.ready(b, Some(1)));
    let cover = screen.gate_sample(a);
    let b_first = through(&two);
    screen.press("恢复节目…");
    assert!(screen.wall.tiles[&a].confirm.is_some());
    // A separate desk changes the hidden scene. Old approval must disappear.
    let mut replacement = red;
    replacement.id = 2;
    one.send(Action::TakeScene(0, replacement, Default::default()))
        .unwrap();
    screen.wait(|s| {
        s.wall.tiles[&a].confirm.is_none()
            && s.wall.tiles[&a]
                .view
                .as_ref()
                .is_some_and(|v| v.report.scene_version == Some(1) && !v.report.scene_pending)
    });
    assert!(
        screen.wall.tiles[&a]
            .view
            .as_ref()
            .unwrap()
            .report
            .gate
            .unwrap()
            .active
    );
    screen.press("恢复节目…");
    screen.press("取消恢复");
    assert!(screen.wall.tiles[&a].confirm.is_none());
    thread::sleep(Duration::from_millis(1250));
    let b_last = through(&two);
    screen.press("恢复节目…");
    screen.press("确认恢复画面和声音");
    screen.wait(|s| {
        s.wall.tiles[&a].view.as_ref().is_some_and(|v| {
            v.report.gate.is_some_and(|g| !g.pending && !g.active)
                && v.pictures.len() == 2
                && v.pictures
                    .iter()
                    .all(|p| s.pixels[&p.texture.id()][0] > 145)
        }) && s.ready(b, Some(1))
    });
    let restore = screen.gate_sample(a);
    assert!(restore > cover + 48000);
    assert_eq!(db.active_id(), b);
    for (session, before) in [(&one, &original_a), (&two, &original_b)] {
        let after = session.snapshot();
        assert!(after.destinations.iter().all(|d| {
            before
                .destinations
                .iter()
                .any(|v| v.destination == d.destination && v.connection == d.connection)
        }));
    }
    screen.press("开启多房间监看");
    assert!(screen.wall.tiles.is_empty());
    thread::sleep(Duration::from_millis(1080));
    for session in [&mut one, &mut two] {
        session.send(Action::Stop).unwrap();
    }
    for sink in outgoing_a.iter_mut().chain(outgoing_b.iter_mut()) {
        finish(sink);
    }
    let mut evidence = vec![];
    for (r, room, dir, origins, green, window) in [
        (&mut one, a, &left, origins_a, false, [cover, restore]),
        (&mut two, b, &right, origins_b, true, [b_first, b_last]),
    ] {
        let id = std::mem::take(&mut r.1);
        let log = orange_sessions::record(&root, room, &id).unwrap();
        assert!(log.lost == 0 && log.recordings.len() == 1 && log.recordings[0].complete);
        assert!(
            log.outputs.len() == 2
                && log
                    .outputs
                    .iter()
                    .all(|d| d.connections.total == 1 && d.retries == 0)
        );
        let movies = movies(dir);
        assert_eq!(movies.len(), 1);
        let outputs = [
            inspect(&movies[0], 0, green, window),
            inspect(&dir.join("one.flv"), origins[0], green, window),
            inspect(&dir.join("two.flv"), origins[1], green, window),
        ];
        evidence.push(json!({"covered":!green,"window_48k":window,"outputs":outputs}));
    }
    assert!(orange_sessions::running(&root).unwrap().is_empty());
    eprintln!(
        "Room multiview evidence {}",
        json!({"rooms":evidence,"thumbnails":4,"targets":4,"stale_restore_disarmed":true,"cross_room_refused":true,"connections_unchanged":true,"private_data_excluded":true,"recordings_sealed":true})
    );
}

#[test]
#[ignore = "Windows DPAPI, isolated Windows profile and packaged room worker"]
fn windows_wall_recording_pause_and_reused_room_address() {
    let home = path("ORANGE_OUTPUT_TEST_HOME");
    assert_eq!(home, path("LOCALAPPDATA"));
    let root = orange_sessions::user_data().unwrap();
    let mut db = RoomStore::open().unwrap();
    let (room, m) = endpoint(&mut db, "Reopen");
    let start = |name: &str, rgb: [u8; 3]| {
        let dir = home.join(name);
        std::fs::create_dir(&dir).unwrap();
        let mut s = Scene::new(1, "Private".into());
        s.background = rgb;
        let (run, sinks, _) = local_scene(&m, &dir, room, 1, s, false);
        assert!(sinks.is_empty());
        run
    };
    let mut first = start("previous", [211, 10, 15]);
    let mut screen = Screen {
        ctx: egui::Context::default(),
        wall: Default::default(),
        rows: orange_sessions::running(&root).unwrap(),
        names: db.rooms().unwrap(),
        pixels: Default::default(),
    };
    screen.press("开启多房间监看");
    screen.wait(|s| {
        s.wall.tiles[&room].view.as_ref().is_some_and(|v| {
            v.pictures.len() == 1
                && v.report.outputs.is_empty()
                && v.report.recording == Recording::Active
        })
    });
    let run = first.snapshot().recording["run"].as_u64().unwrap();
    first.send(Action::PauseRecording(true, Some(run))).unwrap();
    screen.wait(|s| {
        s.wall.tiles[&room]
            .view
            .as_ref()
            .is_some_and(|v| v.report.recording == Recording::Paused)
    });
    first
        .send(Action::PauseRecording(false, Some(run)))
        .unwrap();
    screen.wait(|s| {
        s.wall.tiles[&room]
            .view
            .as_ref()
            .is_some_and(|v| v.report.recording == Recording::Active)
    });
    screen.press("紧急遮挡");
    screen.wait(|s| {
        s.wall.tiles[&room]
            .view
            .as_ref()
            .is_some_and(|v| v.report.gate.is_some_and(|g| g.active && !g.pending))
    });
    screen.press("恢复节目…");
    let stale = screen.wall.tiles[&room].confirm.unwrap();
    let old = screen.wall.tiles[&room].key.clone();
    first.send(Action::Stop).unwrap();
    first.1.clear();
    let until = Instant::now() + Duration::from_secs(6);
    while request(m.address, &m.token, json!({"command":"snapshot"}))
        .ok()
        .flatten()
        .is_some()
    {
        assert!(Instant::now() < until);
        thread::sleep(Duration::from_millis(50));
    }
    let mut next = start("next", [12, 205, 15]);
    assert_ne!(old.session, next.1);
    screen.rows = orange_sessions::running(&root).unwrap();
    screen.draw(vec![]);
    assert!(screen.wall.tiles[&room].confirm.is_none() && screen.wall.tiles[&room].view.is_none());
    screen.wait(|s| {
        s.wall.tiles[&room].view.as_ref().is_some_and(|v| {
            v.pictures.len() == 1 && s.pixels[&v.pictures[0].texture.id()][1] > 150
        })
    });
    screen.press("紧急遮挡");
    screen.wait(|s| {
        s.wall.tiles[&room]
            .view
            .as_ref()
            .is_some_and(|v| v.report.gate.is_some_and(|g| g.active && !g.pending))
    });
    // Both sessions are at the same scene and standby revisions. Only
    // the session identity distinguishes the old return approval.
    assert_eq!(
        Change::from_report(&screen.wall.tiles[&room].view.as_ref().unwrap().report),
        Some(stale)
    );
    let reply = stale
        .submit(old, screen.ctx.clone())
        .recv_timeout(Duration::from_secs(4))
        .unwrap();
    assert!(reply.is_err());
    assert_eq!(
        serde_json::to_value(next.snapshot().standby).unwrap()["active"],
        true
    );
    screen.rows[0].stale = true;
    screen.draw(vec![]);
    assert!(screen.wall.tiles.is_empty());
    next.send(Action::Stop).unwrap();
    next.1.clear();
    assert!(orange_sessions::running(&root).unwrap().is_empty());
    eprintln!(
        "Multiview restart {}",
        json!({"one_canvas":true,"pause_and_resume":true,"same_revision":true,"previous_approval_rejected":true,"stale_tiles_dropped":true})
    );
}

fn row(room: i64) -> RunningRoom {
    RunningRoom {
        session: format!("{room:032x}"),
        id: room,
        elapsed_ms: 1500,
        sending: 0,
        targets: 0,
        retrying: 0,
        stale: false,
        scene_plan: None,
    }
}

#[test]
fn multiview_discards_failed_stale_and_unconfirmed_recovery() {
    use orange_program::room_monitor::{FORMAT, Gate};
    let mut tile = Tile::new(&row(9));
    let mut report = Report {
        format: FORMAT,
        room: 9,
        session: tile.key.session.clone(),
        mode: Mode::Scene,
        scene: Some(7),
        scene_version: Some(1),
        source: Source::Publishing,
        scene_pending: false,
        minimum_sample: 0,
        picture_policy: Some(Default::default()),
        alerts: None,
        gate: Some(Gate {
            revision: 3,
            active: true,
            pending: false,
            blocked: false,
            fallback: false,
            sample_48k: Some(48000),
        }),
        outputs: vec![],
        recording: Recording::Off,
        duration_ms: 0,
        frames: vec![],
    };
    let change = Change::from_report(&report).unwrap();
    assert!(!change.cover);
    report.gate.as_mut().unwrap().pending = true;
    assert!(Change::from_report(&report).is_none());
    report.gate.as_mut().unwrap().pending = false;
    report.gate.as_mut().unwrap().blocked = true;
    assert!(Change::from_report(&report).is_none());
    report.gate.as_mut().unwrap().blocked = false;
    report.gate.as_mut().unwrap().fallback = true;
    assert!(Change::from_report(&report).is_none());
    report.gate.as_mut().unwrap().fallback = false;
    report.scene_pending = true;
    assert!(Change::from_report(&report).is_none());
    report.scene_pending = false;
    report.source = Source::Failed;
    assert!(Change::from_report(&report).is_none());
    report.source = Source::Publishing;
    tile.view = Some(View {
        report,
        at: Instant::now(),
        pictures: vec![],
    });
    let ctx = egui::Context::default();
    tile.change(change, &ctx);
    assert!(tile.action.is_none());
    tile.confirm = Some(change);
    tile.view.as_mut().unwrap().at = Instant::now() - MAX_AGE;
    tile.change(change, &ctx);
    assert!(tile.action.is_none());
}
