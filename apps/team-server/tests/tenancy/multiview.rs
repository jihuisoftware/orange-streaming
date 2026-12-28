//! Live multiview with real standby transitions, transfer and revocation.
//! Every identity, route and asset is local to this temporary database.
use super::*;
use orange_program::scene::{ImageStore, Input, Scene, media::Clip};

pub(super) fn servers() -> Vec<String> {
    let ports = [0, 1].map(|_| TcpListener::bind("127.0.0.1:0").unwrap());
    ports
        .iter()
        .map(|p| format!("rtmp://{}/live", p.local_addr().unwrap()))
        .collect()
}
pub(super) struct Lab<'a> {
    pub(super) dsn: &'a str,
    pub(super) tools: &'a Path,
    pub(super) root: &'a Path,
    pub(super) c: &'a Client,
    pub(super) url: &'a str,
    pub(super) token: &'a str,
    pub(super) team: i64,
}
impl Lab<'_> {
    pub(super) async fn room(&self, index: usize, red: bool, addresses: &[String]) -> Fixture {
        let item = ok(
            self.c,
            self.url,
            self.token,
            json!({"operation":"create_room","request_id":format!("{index:032x}"),
            "draft":{"title":if red{"Red"}else{"Green"},"opening":"private-opening","rundown":{}}}),
        )
        .await;
        let room = item["id"].as_i64().unwrap();
        let outputs = addresses
            .iter()
            .enumerate()
            .map(|(i, server)| {
                json!({"id":format!("out{i}"),"server":server,
            "key_env":"ORANGE_OUTPUT_TEST","canvas":if i==0{"landscape"}else{"portrait"}})
            })
            .collect::<Vec<_>>();
        std::fs::write(
            self.root.join(format!("room-{index}.json")),
            serde_json::to_vec(&json!({
            "team":self.team,"room":room,"name":"Studio","destinations":outputs}))
            .unwrap(),
        )
        .unwrap();
        let (agent, route) = nodes::start_worker(self.dsn, self.root, index, 1);
        let mut agents = vec![agent];
        if red {
            let (spare, second) = nodes::start_worker(self.dsn, self.root, index, 0);
            assert_eq!(route, second);
            agents.push(spare);
        }
        let wav = self.root.join(format!("private-tone-{index}.wav"));
        let tone = if red {
            "sine=frequency=721:sample_rate=48000:duration=4"
        } else {
            "sine=frequency=441:sample_rate=48000:duration=4"
        };
        run(Command::new(self.tools.join("ffmpeg"))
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
                "-n",
            ])
            .arg(&wav));
        let store = ImageStore::new(self.root);
        let mut clip = Clip::new(store.import_clip(&wav).unwrap());
        clip.repeat = true;
        let mut s = Scene::new(1, "private-scene".into());
        s.background = if red { [211, 22, 14] } else { [14, 194, 31] };
        s.add(Input::Media { clip }).unwrap();
        let digest = scenes::publish(self.c, self.url, self.token, &scenes::pack(&s, &store)).await;
        ok(self.c,self.url,self.token,json!({"operation":"choose_scenes","id":room,"revision":1,"scene":digest,"backup":null})).await;
        Fixture {
            token: self.token.into(),
            team: self.team,
            room,
            route,
            _agents: agents,
        }
    }
    pub(super) fn launch(&self, token: &str, test: &str) -> Service {
        Service(self.desktop(token, test).spawn().unwrap())
    }
    pub(super) fn desktop(&self, token: &str, test: &str) -> Command {
        let mut cmd = Command::new(std::env::var_os("ORANGE_TEST_TEAM_WALL_DESK").unwrap());
        cmd.arg(test)
            .args(["--ignored", "--exact", "--nocapture"])
            .env(
                "ORANGE_TEST_TEAM_BASE",
                self.url.strip_suffix("/v1/team").unwrap(),
            )
            .env("ORANGE_TEST_TEAM_MEMBER", token)
            .env("ORANGE_TEAM_WALL_SYNC", self.root)
            .env("LOCALAPPDATA", self.root.join("desk"))
            .env("HOME", self.root.join("desk"));
        cmd
    }
}
pub(super) async fn until(child: &mut Service, marker: Option<PathBuf>) {
    let stop = Instant::now() + Duration::from_secs(60);
    loop {
        if marker.as_ref().is_some_and(|p| p.is_file()) {
            return;
        }
        if let Some(result) = child.0.try_wait().unwrap() {
            assert!(
                result.success() && marker.is_none(),
                "team desk stopped before acknowledgement"
            );
            return;
        }
        assert!(Instant::now() < stop, "team wall timed out");
        sleep(Duration::from_millis(75)).await;
    }
}
fn inspect(tools: &Path, file: &Path, red: bool) -> Value {
    let pixels = scenes::decode(
        tools,
        file,
        &[
            "-an",
            "-vf",
            "scale=16:16:flags=area",
            "-fps_mode",
            "passthrough",
            "-pix_fmt",
            "rgb24",
            "-f",
            "rawvideo",
        ],
    );
    let frames = pixels.as_chunks::<768>().0;
    let bytes = scenes::decode(
        tools,
        file,
        &["-vn", "-ac", "1", "-ar", "48000", "-f", "s16le"],
    );
    let pcm = bytes.as_chunks::<2>().0;
    let peak = |a: usize, b: usize| {
        pcm[a..b]
            .iter()
            .map(|p| i16::from_le_bytes(*p).unsigned_abs())
            .max()
            .unwrap()
    };
    let mut covered = vec![];
    for (n, frame) in frames.iter().enumerate() {
        let [r, g, b] = [frame[0], frame[1], frame[2]];
        if !red {
            assert!(g > 135 && r < 70 && b < 80, "unexpected green frame {n}");
        } else if r < 95 && g < 95 && b < 95 {
            covered.push(n);
        } else {
            assert!(r > 145 && g < 70 && b < 80, "unexpected red frame {n}");
        }
    }
    assert!(frames.len() > 100 && pcm.len() > 144000);
    let maximum = peak(9600, pcm.len() - 9600);
    assert!(maximum > 500);
    let mut quiet = None;
    let mut after = None;
    if red {
        let first = *covered.first().unwrap();
        let last = *covered.last().unwrap();
        assert!(
            first > 15
                && last + 30 < frames.len()
                && covered.len() == last - first + 1
                && covered.len() >= 25
        );
        let during = peak((first + 6) * 1920, (last - 6) * 1920);
        let restored = peak((last + 28) * 1920, pcm.len() - 1920);
        assert!(
            during <= 8 && restored > 500,
            "standby peak {during} restored {restored}"
        );
        quiet = Some(during);
        after = Some(restored);
    } else {
        for block in pcm[9600..pcm.len() - 9600].as_chunks::<24000>().0 {
            assert!(
                block
                    .iter()
                    .map(|p| i16::from_le_bytes(*p).unsigned_abs())
                    .max()
                    .unwrap()
                    > 500
            );
        }
    }
    json!({"frames":frames.len(),"samples":pcm.len(),"covered":covered.len(),"peak":maximum,"standby_peak":quiet,"restored_peak":after})
}

pub(crate) async fn verify(dsn: &str, root: &Path) {
    let tools = PathBuf::from(std::env::var_os("ORANGE_TEST_REPLY_TOOLS").unwrap());
    let team = admin(dsn, "Monitor team");
    let foreign = admin(dsn, "Foreign");
    let token = team["token"].as_str().unwrap();
    let (_service, url) = start(dsn);
    let url = url.as_str();
    let c = &Client::builder().no_proxy().build().unwrap();
    let ws = ok(c, url, token, json!({"operation":"workspace"})).await;
    let lab = Lab {
        dsn,
        tools: &tools,
        root,
        c,
        url,
        token,
        team: ws["id"].as_i64().unwrap(),
    };
    let invite = |name, role| json!({"operation":"invite","invite":{"name":name,"role":role}});
    let operator = ok(c, url, token, invite("Operator", "operator")).await;
    let viewer = ok(c, url, token, invite("Viewer", "viewer")).await;
    let op = operator["token"].as_str().unwrap();
    let read = viewer["token"].as_str().unwrap();
    let red = servers();
    let a = lab.room(41, true, &red).await;
    let green = servers();
    let b = lab.room(42, false, &green).await;
    let mut left = receivers(&tools, root, &red, "red");
    let mut right = receivers(&tools, root, &green, "green");
    let start = |f: &Fixture, nonce| {
        let mut cmd = booking(f, 0, 170, nonce);
        cmd["booking"]["revision"] = 2.into();
        cmd
    };
    let id = ok(c, url, token, start(&a, 800)).await["id"].clone();
    let other = ok(c, url, token, start(&b, 801)).await["id"].clone();
    wait_state(c, url, &a, &id, "sending").await;
    wait_state(c, url, &b, &other, "sending").await;
    let one = wait_outputs(c, url, &a, &id, None).await;
    let two = wait_outputs(c, url, &b, &other, None).await;
    let ask = json!({"operation":"multiview"});
    let page = ok(c, url, read, ask.clone()).await;
    let items = page["items"].as_array().unwrap();
    assert_eq!(items.len(), 2);
    assert_eq!(items[0]["show"], id);
    assert!(
        items
            .iter()
            .all(|i| i["controls"].is_null() && i["sending"] == 2)
    );
    let raw = page.to_string();
    for marker in [
        "private-",
        "127.0.0.1",
        "schedule-test",
        "media_fade",
        "draft",
        "scene_digest",
        "node-cache",
    ] {
        assert!(!raw.contains(marker));
    }
    let cursor = json!({"show":id,"generation":1,"canvas":"landscape","sample_48k":0});
    let outside = ok(
        c,
        url,
        foreign["token"].as_str().unwrap(),
        json!({"operation":"multiview","cursors":[cursor]}),
    )
    .await;
    assert_eq!(outside["items"], json!([]));
    let dup = json!({"operation":"multiview","cursors":[cursor,cursor]});
    assert_eq!(
        call(c, url, token, dup).await.0,
        StatusCode::UNPROCESSABLE_ENTITY
    );
    let second_page = ok(c, url, op, json!({"operation":"multiview","after":id})).await;
    assert_eq!(second_page["items"].as_array().unwrap().len(), 1);
    assert_eq!(second_page["items"][0]["show"], other);
    let cue = json!({"operation":"live_cue","id":id,"generation":1,"request_id":"c".repeat(32),"cue":{"kind":"switch_scene","expected":0,"backup":true}});
    assert_eq!(
        call(c, url, read, cue.clone()).await.0,
        StatusCode::FORBIDDEN
    );
    assert_eq!(
        call(c, url, foreign["token"].as_str().unwrap(), cue.clone())
            .await
            .0,
        StatusCode::NOT_FOUND
    );
    let mut desk = lab.launch(
        op,
        "team::wall::tests::native_team_wall_operator_switch_and_restore",
    );
    until(&mut desk, None).await;
    let before = wait_outputs(c, url, &a, &id, None).await;
    assert_eq!(before["scene_control"]["revision"], 2);
    assert_eq!(before["scene_control"]["backup"], false);
    let fade = &before["media_fade"]["reading"]["last"];
    assert_eq!(fade["edit"]["fade_ms"], 1000);
    assert_eq!(fade["edit"]["target"], 100);
    assert_eq!(fade["from"], 0);
    assert_eq!(fade["sample_48k"], before["scene_control"]["sample_48k"]);
    let log = ok(c, url, token, json!({"operation":"events","after":0})).await;
    let returns = log
        .as_array()
        .unwrap()
        .iter()
        .filter(|r| r["action"] == "media_return_result" && r["member"] == operator["id"])
        .count();
    assert_eq!(returns, 1);
    for n in 0..2 {
        assert_eq!(
            one["delivery"][n]["connection"],
            before["delivery"][n]["connection"]
        );
    }
    let mut viewer_desk = lab.launch(
        read,
        "team::wall::tests::native_team_wall_viewer_tracks_transfer_and_revocation",
    );
    until(&mut viewer_desk, Some(root.join("viewer-ready"))).await;
    let options = ok(
        c,
        url,
        token,
        json!({"operation":"transfer_options","id":id,"generation":1}),
    )
    .await;
    let target = &options["targets"][0]["node"];
    assert!(target.is_i64());
    ok(c,url,token,json!({"operation":"transfer_show","request":{"show":id,"generation":1,"target":target,"request_id":format!("{:032x}",700)}})).await;
    scenes::end(&mut left).await;
    let mut next = receivers(&tools, root, &red, "second");
    until(&mut viewer_desk, Some(root.join("viewer-migrated"))).await;
    assert_eq!(call(c, url, op, cue).await.0, StatusCode::CONFLICT);
    let migrated = ok(c, url, op, ask.clone()).await;
    assert_eq!(migrated["items"][0]["generation"], 2);
    assert_eq!(migrated["items"][0]["picture"], "slate");
    assert_eq!(migrated["items"][1]["generation"], 1);
    ok(c,url,token,json!({"operation":"change_member","id":viewer["id"],"change":{"active":false,"role":"viewer"}})).await;
    until(&mut viewer_desk, None).await;
    assert_eq!(call(c, url, read, ask).await.0, StatusCode::UNAUTHORIZED);
    let unaffected = wait_outputs(c, url, &b, &other, None).await;
    assert_eq!(unaffected["scene_control"]["revision"], 0);
    for n in 0..2 {
        assert_eq!(
            two["delivery"][n]["connection"],
            unaffected["delivery"][n]["connection"]
        );
    }
    for (f, show) in [(&a, &id), (&b, &other)] {
        ok(c, url, token, json!({"operation":"stop_booking","id":show})).await;
        wait_state(c, url, f, show, "ended").await;
    }
    scenes::end(&mut right).await;
    scenes::end(&mut next).await;
    let mut outputs = vec![];
    for (prefix, is_red) in [("red", true), ("green", false)] {
        for n in 0..2 {
            outputs.push(inspect(
                &tools,
                &root.join(format!("{prefix}-{n}.flv")),
                is_red,
            ));
        }
    }
    let mut standby = vec![];
    for n in 0..2 {
        let file = root.join(format!("second-{n}.flv"));
        let pixels = scenes::decode(
            &tools,
            &file,
            &[
                "-an",
                "-vf",
                "scale=16:16:flags=area",
                "-pix_fmt",
                "rgb24",
                "-f",
                "rawvideo",
            ],
        );
        let frames = pixels.as_chunks::<768>().0;
        assert!(frames.len() > 10 && frames.iter().all(|p| p[0] < 95 && p[1] < 95 && p[2] < 95));
        let audio = scenes::decode(
            &tools,
            &file,
            &["-vn", "-ar", "48000", "-ac", "1", "-f", "s16le"],
        );
        assert!(
            audio.len() > 20000
                && audio
                    .as_chunks::<2>()
                    .0
                    .iter()
                    .map(|p| i16::from_le_bytes(*p).unsigned_abs())
                    .max()
                    .unwrap()
                    <= 8
        );
        standby.push(frames.len());
    }
    eprintln!(
        "Team multiview evidence {}",
        json!({"outputs":outputs,"takeover_slate_frames":standby,"two_rooms":true,"viewer_read_only":true,
        "revocation_cleared":true,"foreign_empty":true,"stale_generation_denied":true,"green_unchanged":true,"no_private_fields":true,"operator_fade_return":true,"return_audits":returns,"fade_ms":fade["edit"]["fade_ms"],"restored_at":fade["sample_48k"]})
    );
}
