//! A host-free scene on two real loopback receivers. Verify the operator,
//! supervisor, media clock, audit trail and standby across two generations.
use super::*;
use orange_program::{
    scene::{ImageStore, Input, Scene, media::Clip},
    team::media_fade::Reading,
};

struct Desk<'a> {
    client: &'a Client,
    url: &'a str,
    operator: &'a str,
    id: i64,
}
impl Desk<'_> {
    fn edit(&self, generation: i32, id: u64, r: Reading, target: u8, fade_ms: u16) -> Value {
        json!({"operation":"live_cue","id":self.id,"generation":generation,"request_id":format!("{id:032x}"),
            "cue":{"kind":"media_fade","edit":{"scene_revision":r.scene_revision,"revision":r.revision,
                "target":target,"fade_ms":fade_ms}}})
    }
    async fn wait(
        &self,
        generation: i32,
        condition: impl Fn(&Reading) -> bool,
    ) -> (Reading, Value) {
        let end = Instant::now() + Duration::from_secs(24);
        loop {
            let desk = ok(
                self.client,
                self.url,
                self.operator,
                json!({"operation":"console","id":self.id}),
            )
            .await;
            let status = &desk["media_fade"];
            if desk["generation"] == generation
                && status["fresh"] == true
                && status["pending"] == false
                && let Ok(r) = serde_json::from_value::<Reading>(status["reading"].clone())
                && r.valid()
                && !r.pending
                && condition(&r)
            {
                return (r, desk);
            }
            assert!(
                Instant::now() < end,
                "generation {generation} reading {status} requests {} scene {}",
                desk["requests"],
                desk["scene_control"]
            );
            sleep(Duration::from_millis(120)).await;
        }
    }
    async fn confirm_return(
        &self,
        scene: u64,
        target: u8,
    ) -> orange_program::team::media_fade::Receipt {
        let (r, status) = self
            .wait(2, |v| {
                v.scene_revision == scene
                    && v.last
                        .is_some_and(|last| last.edit.scene_revision + 1 == scene)
            })
            .await;
        let receipt = r.last.unwrap();
        assert_eq!(receipt.from, Some(0));
        assert_eq!(receipt.edit.target, target);
        assert_eq!(status["requests"][0]["state"], "accepted");
        assert_eq!(status["scene_control"]["receipt"], receipt.id);
        assert_eq!(status["scene_control"]["sample_48k"], receipt.sample_48k);
        assert_eq!(status["scene_control"]["backup"], false);
        receipt
    }
    async fn apply(&self, generation: i32, cmd: Value) -> (Reading, Value) {
        let first = ok(self.client, self.url, self.operator, cmd.clone()).await;
        let id = first["requests"][0]["id"].as_i64().unwrap();
        assert_eq!(first["requests"][0]["kind"], "media_fade");
        let retry = ok(self.client, self.url, self.operator, cmd).await;
        assert_eq!(retry["requests"][0]["id"], id);
        let (r, desk) = self
            .wait(generation, |v| v.last.is_some_and(|last| last.id == id))
            .await;
        assert!(r.last.unwrap().from.is_some());
        assert_eq!(desk["requests"][0]["state"], "accepted");
        (r, desk)
    }
}

fn decode(tools: &Path, file: &Path) -> Vec<i16> {
    let out = scenes::decode(
        tools,
        file,
        &["-vn", "-ar", "48000", "-ac", "1", "-f", "s16le"],
    );
    out.as_chunks::<2>()
        .0
        .iter()
        .map(|v| i16::from_le_bytes(*v))
        .collect()
}

fn measure(samples: &[i16], reference_at: u64, points: &[(u64, f64)]) -> Value {
    let rms = |t: u64| {
        let start = t as usize - 1920;
        let sum = samples[start..start + 3840]
            .iter()
            .map(|v| f64::from(*v).powi(2))
            .sum::<f64>();
        (sum / 3840.).sqrt()
    };
    let reference = rms(reference_at);
    assert!(reference > 1200., "reference {reference}");
    let mut worst = 0_f64;
    let mut measurements = vec![];
    for &(at, expected) in points {
        let level = rms(at) / reference;
        worst = worst.max((level - expected).abs());
        assert!(
            (level - expected).abs() < 0.08,
            "at {at} got {level} expected {expected}"
        );
        measurements.push([
            at,
            (expected * 10000.).round() as u64,
            (level * 10000.).round() as u64,
        ]);
    }
    json!({"reference_rms":reference,"samples":samples.len(),"points":measurements,"max_error":worst})
}

fn verify_return(
    tools: &Path,
    file: &Path,
    samples: &[i16],
    fade: u64,
    cover: u64,
    mute: u64,
) -> Value {
    let rgb = scenes::decode(
        tools,
        file,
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
    let frames = rgb.as_chunks::<768>().0;
    let mut changes = vec![];
    let mut was_primary = false;
    for (index, pic) in frames.iter().enumerate() {
        let green = pic
            .as_chunks::<3>()
            .0
            .iter()
            .filter(|p| p[0] < 85 && p[1] > 145 && p[2] < 120)
            .count();
        let primary = green > 128;
        if primary != was_primary {
            changes.push(index as u64 * 1920);
            was_primary = primary;
        }
    }
    assert_eq!(changes, [fade, cover, mute]);
    let peak = |at: u64, n: usize| {
        samples[at as usize..at as usize + n]
            .iter()
            .map(|s| s.unsigned_abs())
            .max()
            .unwrap()
    };
    let onset = peak(fade, 4800);
    let silent = peak(mute, 38400);
    assert!(onset > 100 && onset < 600, "opening 100 ms peak {onset}");
    assert!(silent <= 8, "muted 800 ms peak {silent}");
    json!({"frames":frames.len(),"changes_48k":changes,"initial_peak_100ms":onset,"silent_peak_800ms":silent})
}

pub(crate) async fn verify(dsn: &str, root: &Path, legacy: bool) {
    let tools = PathBuf::from(
        std::env::var_os("ORANGE_TEST_MEDIA_FADE_TOOLS").expect("set ORANGE_TEST_MEDIA_FADE_TOOLS"),
    );
    let tools = tools.as_path();
    let old = legacy.then(|| {
        std::env::var_os("ORANGE_TEST_OLD_TEAM_SERVER")
            .expect("set ORANGE_TEST_OLD_TEAM_SERVER to the 0.2.153 node")
    });
    // An old node must attach before the service upgrades schema 24.
    // Leave both node processes online while replacing the API process.
    let binary = || old.as_ref().map_or_else(server, Command::new);
    let other = bootstrap(dsn, "Other team", binary());
    let (prior_service, prior_url) = start_with(dsn, binary());
    let c = &Client::builder().no_proxy().build().unwrap();
    let dir = root.join("fade");
    std::fs::create_dir(&dir).unwrap();
    let ports = [0, 1].map(|_| TcpListener::bind("127.0.0.1:0").unwrap());
    let servers = ports
        .each_ref()
        .map(|p| format!("rtmp://{}/live", p.local_addr().unwrap()));
    drop(ports);
    let f = fixture_with_nodes(dsn, c, &prior_url, &dir, 19, &servers, binary).await;
    let (_service, url) = if legacy {
        drop(prior_service);
        start(dsn)
    } else {
        (prior_service, prior_url)
    };
    let url = url.as_str();
    let wav = dir.join("private-audio.wav");
    run(Command::new(tools.join("ffmpeg"))
        .args([
            "-v",
            "error",
            "-nostdin",
            "-f",
            "lavfi",
            "-i",
            "sine=frequency=750:sample_rate=48000:duration=24",
            "-c:a",
            "pcm_s16le",
            "-n",
        ])
        .arg(&wav));
    let store = ImageStore::new(&dir);
    let mut clip = Clip::new(store.import_clip(&wav).unwrap());
    clip.repeat = true;
    let mut scene = Scene::new(1, "Private programme".into());
    scene.background = [12, 210, 58];
    scene.add(Input::Media { clip }).unwrap();
    let digest = scenes::publish(c, url, &f.token, &scenes::pack(&scene, &store)).await;
    ok(
        c,
        url,
        &f.token,
        json!({"operation":"choose_scenes","id":f.room,"revision":1,"scene":digest,"backup":null}),
    )
    .await;
    let invite = |name, role| json!({"operation":"invite","invite":{"name":name,"role":role}});
    let operator = ok(c, url, &f.token, invite("Desk", "operator")).await;
    let viewer = ok(c, url, &f.token, invite("Read", "viewer")).await;
    let op = operator["token"].as_str().unwrap();
    let mut sinks = receivers(tools, &dir, &servers, "first");
    let mut b = booking(&f, 0, 145, 100);
    b["booking"]["revision"] = 2.into();
    let booked = ok(c, url, &f.token, b).await;
    let id = &booked["id"];
    let desk = Desk {
        client: c,
        url,
        operator: op,
        id: id.as_i64().unwrap(),
    };
    wait_state(c, url, &f, id, "sending").await;
    wait_outputs(c, url, &f, id, None).await;
    let (before, initial) = desk.wait(1, |r| r.through_48k >= 57600).await;
    assert_eq!((before.current, before.revision), (1_000_000, 0));
    assert!(initial["gesture"].is_null());
    let first = desk.edit(1, 101, before, 25, 1000);
    for (token, code) in [
        (viewer["token"].as_str().unwrap(), StatusCode::FORBIDDEN),
        (other["token"].as_str().unwrap(), StatusCode::NOT_FOUND),
    ] {
        assert_eq!(call(c, url, token, first.clone()).await.0, code);
    }
    assert_eq!(
        call(c, url, op, desk.edit(1, 102, before, 101, 1000))
            .await
            .0,
        StatusCode::UNPROCESSABLE_ENTITY
    );
    let (lowered, ack) = desk.apply(1, first.clone()).await;
    assert_eq!(initial["remaining_calls"], ack["remaining_calls"]);
    assert_eq!(lowered.last.unwrap().from, Some(1_000_000));
    let start = lowered.last.unwrap().sample_48k;
    assert_eq!(
        call(c, url, op, desk.edit(1, 103, before, 0, 1000)).await.0,
        StatusCode::CONFLICT
    );
    assert_eq!(
        call(c, url, op, desk.edit(1, 101, lowered, 50, 1000))
            .await
            .0,
        StatusCode::CONFLICT
    );
    let (quiet, _) = desk
        .wait(1, |r| r.current == 250000 && r.through_48k > start + 62400)
        .await;
    let (ramp, _) = desk.apply(1, desk.edit(1, 104, quiet, 100, 10000)).await;
    let up = ramp.last.unwrap().sample_48k;
    let cover = scenes::switch(c, url, &f, id, 1, 0, true).await;
    let held_at = cover["sample_48k"].as_u64().unwrap();
    let (held, _) = desk
        .wait(1, |r| {
            r.scene_revision == 1 && r.remaining_ms == 0 && r.through_48k > held_at + 28800
        })
        .await;
    assert!(held.current > 250000 && held.current < 1_000_000);
    let expected = 250000 + ((held_at - up) * 750000 + 240000) / 480000;
    assert_eq!(u64::from(held.current), expected);
    assert_eq!(
        call(c, url, op, desk.edit(1, 105, held, 0, 0)).await.0,
        StatusCode::UNPROCESSABLE_ENTITY
    );
    let restored = scenes::switch(c, url, &f, id, 1, 1, false).await;
    let resume = restored["sample_48k"].as_u64().unwrap();
    let (live, active) = desk
        .wait(1, |r| {
            r.scene_revision == 2 && r.through_48k > resume + 28800
        })
        .await;
    assert_eq!(live.current, held.current);
    assert_eq!(
        call(c, url, op, desk.edit(1, 106, held, 0, 0)).await.0,
        StatusCode::CONFLICT
    );
    let (off, _) = desk.apply(1, desk.edit(1, 107, live, 0, 500)).await;
    let down = off.last.unwrap().sample_48k;
    let (silent, end) = desk
        .wait(1, |r| r.current == 0 && r.through_48k > down + 48000)
        .await;
    for i in 0..2 {
        assert_eq!(
            initial["delivery"][i]["connection"],
            active["delivery"][i]["connection"]
        );
        assert_eq!(
            active["delivery"][i]["connection"],
            end["delivery"][i]["connection"]
        );
        assert_eq!(end["delivery"][i]["source_origin_ms"], 0);
    }
    let options = ok(
        c,
        url,
        &f.token,
        json!({"operation":"transfer_options","id":id,"generation":1}),
    )
    .await;
    let target = &options["targets"][0]["node"];
    assert!(target.is_i64());
    ok(
        c,
        url,
        &f.token,
        json!({"operation":"transfer_show","request":{"show":id,"generation":1,
        "target":target,"request_id":format!("{:032x}",108)}}),
    )
    .await;
    scenes::end(&mut sinks).await;
    let mut next = receivers(tools, &dir, &servers, "next");
    let (spare, attached) = desk.wait(2, |r| r.through_48k >= 38400).await;
    assert_eq!(attached["scene_control"]["backup"], true);
    assert_eq!(
        (spare.revision, spare.current, spare.last),
        (0, 1_000_000, None)
    );
    assert_eq!(
        call(c, url, op, desk.edit(1, 109, silent, 50, 0)).await.0,
        StatusCode::CONFLICT
    );
    let desktop = std::env::var_os("ORANGE_TEST_TEAM_FADE_DESK").filter(|_| !legacy);
    let click = |name: &str| {
        let status = Command::new(desktop.as_ref().unwrap())
            .arg(format!("team::console::tests::{name}"))
            .args(["--ignored", "--exact", "--nocapture"])
            .env(
                "ORANGE_TEST_TEAM_BASE",
                url.strip_suffix("/v1/team").unwrap(),
            )
            .env("ORANGE_TEST_TEAM_MEMBER", op)
            .env("ORANGE_FADE_SHOW", desk.id.to_string())
            .env("ORANGE_FADE_ROOM", f.room.to_string())
            .env("LOCALAPPDATA", dir.join("desk"))
            .env("HOME", dir.join("desk"))
            .status()
            .unwrap();
        assert!(status.success());
    };
    let return_request = |counter, reading| {
        let mut cmd = desk.edit(2, counter, reading, 100, 1000);
        cmd["cue"]["kind"] = "return_media".into();
        cmd
    };
    assert_eq!(attached["media_return"], !legacy);
    let stale = return_request(112, spare);
    for (member, code) in [
        (viewer["token"].as_str().unwrap(), StatusCode::FORBIDDEN),
        (other["token"].as_str().unwrap(), StatusCode::NOT_FOUND),
    ] {
        assert_eq!(call(c, url, member, stale.clone()).await.0, code);
    }
    if legacy {
        // An older supervisor cannot deserialize the combined cue. The
        // service must keep it out of the queue, even on a direct API call.
        assert_eq!(
            call(c, url, op, stale.clone()).await.0,
            StatusCode::UNPROCESSABLE_ENTITY
        );
    } else {
        for (field, v) in [("scene_revision", 1), ("revision", 1)] {
            let mut invalid = stale.clone();
            invalid["cue"]["edit"][field] = v.into();
            assert_eq!(call(c, url, op, invalid).await.0, StatusCode::CONFLICT);
        }
    }
    let mut invalid = stale.clone();
    invalid["cue"]["edit"]["target"] = 0.into();
    assert_eq!(
        call(c, url, op, invalid).await.0,
        StatusCode::UNPROCESSABLE_ENTITY
    );
    let (returned, fade_in) = if desktop.is_some() {
        click("native_operator_fades_in_on_the_first_primary_frame");
        let receipt = desk.confirm_return(1, 100).await;
        (receipt.sample_48k, Some(receipt))
    } else {
        let resumed = scenes::switch(c, url, &f, id, 2, 0, false).await;
        (resumed["sample_48k"].as_u64().unwrap(), None)
    };
    assert_eq!(
        call(c, url, op, stale.clone()).await.0,
        StatusCode::UNPROCESSABLE_ENTITY
    );
    let (again, _) = desk
        .wait(2, |r| {
            r.scene_revision == 1 && r.through_48k > returned + 86400 && r.current == 1_000_000
        })
        .await;
    let (new, _) = desk.apply(2, desk.edit(2, 110, again, 50, 1000)).await;
    let start2 = new.last.unwrap().sample_48k;
    let (settled, _) = desk
        .wait(2, |r| r.current == 500000 && r.through_48k > start2 + 67200)
        .await;
    let ui_result = if desktop.is_some() {
        click("native_operator_restores_the_team_media_gain");
        let (full, reply) = desk
            .wait(2, |v| {
                v.current == 1_000_000
                    && v.last.is_some_and(|last| {
                        last.edit.target == 100 && v.through_48k > last.sample_48k + 43200
                    })
            })
            .await;
        assert_eq!(reply["requests"][0]["state"], "accepted");
        let receipt = full.last.unwrap();
        assert_eq!(receipt.from, Some(500000));
        assert_eq!(receipt.edit.fade_ms, 500);
        Some(receipt)
    } else {
        None
    };
    let silent_return = if desktop.is_some() {
        let cover = scenes::switch(c, url, &f, id, 2, 1, true).await;
        let at = cover["sample_48k"].as_u64().unwrap();
        let (_, standby) = desk
            .wait(2, |r| r.scene_revision == 2 && r.through_48k > at + 33600)
            .await;
        assert_eq!(standby["scene_control"]["backup"], true);
        assert_eq!(call(c, url, op, stale).await.0, StatusCode::CONFLICT);
        click("native_operator_keeps_media_silent_on_return");
        let receipt = desk.confirm_return(3, 0).await;
        let (_, desk_now) = desk
            .wait(2, |r| {
                r.through_48k > receipt.sample_48k + 48000 && r.current == 0
            })
            .await;
        for i in 0..2 {
            assert_eq!(
                attached["delivery"][i]["connection"],
                desk_now["delivery"][i]["connection"]
            );
        }
        Some((at, receipt))
    } else {
        None
    };
    ok(c,url,&f.token,json!({"operation":"change_member","id":operator["id"],"change":{"role":"viewer","active":true}})).await;
    assert_eq!(
        call(c, url, op, desk.edit(2, 111, settled, 0, 0)).await.0,
        StatusCode::FORBIDDEN
    );
    dispatch::stop(c, url, &f, id, &mut next).await;
    let log = ok(c, url, &f.token, json!({"operation":"events","after":0})).await;
    let reports = log
        .as_array()
        .unwrap()
        .iter()
        .filter(|v| v["action"] == "media_fade_result")
        .collect::<Vec<_>>();
    assert_eq!(reports.len(), 4 + usize::from(ui_result.is_some()));
    assert!(reports.iter().all(
        |v| v["detail"].as_str().unwrap().contains("accepted") && v["member"] == operator["id"]
    ));
    let returns = log
        .as_array()
        .unwrap()
        .iter()
        .filter(|v| v["action"] == "media_return_result")
        .collect::<Vec<_>>();
    assert_eq!(returns.len(), if desktop.is_some() { 2 } else { 0 });
    for receipt in [fade_in, silent_return.map(|v| v.1)].into_iter().flatten() {
        assert!(returns.iter().any(|v| {
            v["member"] == operator["id"]
                && v["detail"]
                    .as_str()
                    .unwrap()
                    .contains(&format!("#{} ·", receipt.id))
        }));
    }
    let held_ratio = f64::from(held.current) / 1_000_000.;
    let mut lanes = vec![];
    let mut aligned = vec![];
    for i in 0..2 {
        let a = decode(tools, &dir.join(format!("first-{i}.flv")));
        let b = decode(tools, &dir.join(format!("next-{i}.flv")));
        let original = measure(
            &a,
            start - 24000,
            &[
                (start + 12000, 0.8125),
                (start + 24000, 0.625),
                (start + 57600, 0.25),
                (held_at + 14400, 0.),
                (resume + 14400, held_ratio),
                (down + 12000, held_ratio / 2.),
                (down + 38400, 0.),
            ],
        );
        let mut points = vec![
            (returned - 14400, 0.),
            (start2 + 24000, 0.75),
            (start2 + 57600, 0.5),
        ];
        if let Some(r) = ui_result {
            points.extend([(r.sample_48k + 12000, 0.75), (r.sample_48k + 38400, 1.)]);
        }
        if let Some((at, receipt)) = silent_return {
            let silent = receipt.sample_48k;
            // For a linear fade from zero, the RMS of the envelope over
            // an 80 ms window exceeds its midpoint, especially at onset.
            let ramp_rms = |centre: f64| (centre * centre + 0.08 * 0.08 / 12.).sqrt();
            points.extend([
                (returned + 1920, ramp_rms(0.04)),
                (returned + 12000, ramp_rms(0.25)),
                (returned + 24000, ramp_rms(0.5)),
                (returned + 36000, ramp_rms(0.75)),
                (returned + 60000, 1.),
                (at + 14400, 0.),
                (silent + 1920, 0.),
                (silent + 33600, 0.),
            ]);
            aligned.push(verify_return(
                tools,
                &dir.join(format!("next-{i}.flv")),
                &b,
                returned,
                at,
                silent,
            ));
        }
        let replacement = measure(&b, start2 - 24000, &points);
        lanes.push(json!({"first":original,"next":replacement}));
    }
    eprintln!(
        "Team media fade evidence {}",
        json!({"legacy_playout":legacy,"offered":attached["media_return"],"lanes":lanes,"return_checks":aligned,"fade_in":fade_in,"silent_return":silent_return,"return_audits":returns.len(),"desktop":ui_result,"receipts":[lowered.last,ramp.last,off.last,new.last],
        "cover":held_at,"restore":resume,"held":held.current,"replacement_primary":returned,"audit_results":reports.len(),
        "two_generations":true,"viewer_denied":true,"other_team_denied":true,"duplicate_once":true,
        "revision_rejected":true,"scene_fenced":true,"old_generation_rejected":true,"downgrade_denied":true,
        "primary_connections_kept":true,"model_allowance_unchanged":true})
    );
}
