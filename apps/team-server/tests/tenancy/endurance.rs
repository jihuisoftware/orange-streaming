//! Isolated two-team rehearsal. Uses the real team HTTP service, leases,
//! workers, model, TTS and four independent decoding receivers. This is
//! a single-machine test and cannot establish physical-node isolation.
use super::*;
use orange_program::scene::{ImageStore, Input, Rect, Scene};
use std::io::Write;

#[path = "receiver.rs"]
mod receiver;
use receiver::{Receiver, Stats};

struct Room<'a> {
    api: &'a str,
    client: &'a Client,
    f: Fixture,
    show: Value,
    slot: usize,
    receivers: Vec<Receiver>,
    links: Vec<links::Link>,
}

fn marker(scene: &mut Scene, color: u8, portrait: bool) {
    scene.add(Input::Solid { rgb: [color; 3] }).unwrap();
    let layer = scene.layers.last_mut().unwrap();
    layer.landscape.bounds = Rect {
        x: 0,
        y: 0,
        w: 150,
        h: 150,
    };
    layer.portrait.bounds = layer.landscape.bounds;
    layer.landscape.visible = !portrait;
    layer.portrait.visible = portrait;
}

impl<'a> Room<'a> {
    async fn open(
        dsn: &str,
        client: &'a Client,
        api: &'a str,
        dir: &Path,
        tools: &Path,
        slot: usize,
        seconds: u64,
    ) -> Self {
        let token = admin(dsn, &format!("耐久测试组{slot}"))["token"]
            .as_str()
            .unwrap()
            .to_owned();
        let team = ok(client, api, &token, json!({"operation":"workspace"})).await["id"]
            .as_i64()
            .unwrap();
        let room=ok(client,api,&token,json!({"operation":"create_room","request_id":format!("{slot:032x}"),
            "draft":{"title":format!("测试房间{slot}"),"opening":"","rundown":{"review_answers":true}}})).await["id"].as_i64().unwrap();
        let (actor, colors) = if slot == 1 {
            ("orange-duck", [[24, 152], [56, 184]])
        } else {
            ("studio-fox", [[88, 216], [120, 240]])
        };
        let mut main = Scene::new(1, "主持".into());
        main.add(Input::Avatar {
            digest: orange_avatar::Asset::Builtin { id: actor.into() }
                .content_digest()
                .unwrap()
                .into(),
        })
        .unwrap();
        let mut backup = Scene::new(2, "静音备用".into());
        for (i, pair) in colors.iter().enumerate() {
            marker(&mut main, pair[0], i == 1);
            marker(&mut backup, pair[1], i == 1);
        }
        let store = ImageStore::new(dir);
        let live = scenes::publish(client, api, &token, &scenes::pack(&main, &store)).await;
        let silent = scenes::publish(client, api, &token, &scenes::pack(&backup, &store)).await;
        let revision = ok(
            client,
            api,
            &token,
            json!({"operation":"choose_scenes","id":room,"revision":1,
            "scene":live,"backup":silent}),
        )
        .await["revision"]
            .clone();
        let mut receivers = Vec::new();
        let mut links = Vec::new();
        let mut targets = Vec::new();
        for (i, pair) in colors.into_iter().enumerate() {
            let backend = TcpListener::bind("127.0.0.1:0")
                .unwrap()
                .local_addr()
                .unwrap();
            receivers.push(Receiver::open(
                tools,
                &format!("rtmp://{backend}/live"),
                pair,
                i == 1,
            ));
            let link = links::Link::new(backend).await;
            targets.push(
                json!({"id":format!("out{i}"),"server":format!("rtmp://{}/live",link.addr),
                "canvas":if i==0{"landscape"}else{"portrait"},"key_env":"ORANGE_OUTPUT_TEST"}),
            );
            links.push(link);
        }
        let profile =
            json!({"team":team,"room":room,"name":"本机双路","actor":actor,"destinations":targets});
        std::fs::write(
            dir.join(format!("room-{slot}.json")),
            serde_json::to_vec(&profile).unwrap(),
        )
        .unwrap();
        let (process, route) = nodes::start_worker(dsn, dir, slot, 1);
        let f = Fixture {
            token,
            room,
            team,
            route,
            _agents: vec![process],
        };
        billing::pricing(
            client,
            api,
            &f,
            json!({"programme_fen_hour":3600,"output_fen_hour":1800,"model_fen_call":17,
            "budget_fen":0,"deny_over_budget":false,"calls_per_show":10000}),
        )
        .await;
        let mut book = booking(&f, 0, seconds as i64 + 600, slot as u64 + 20);
        book["booking"]["revision"] = revision;
        Self {
            api,
            client,
            f,
            show: book,
            slot,
            receivers,
            links,
        }
    }
    async fn request(&self, action: Value) -> Value {
        ok(self.client, self.api, &self.f.token, action).await
    }
    async fn start(&mut self) {
        let booked = self.request(self.show.clone()).await;
        self.show = booked["id"].clone();
        assert!(self.show.is_number());
        wait_state(self.client, self.api, &self.f, &self.show, "sending").await;
        let state = wait_outputs(self.client, self.api, &self.f, &self.show, None).await;
        assert_eq!(state["scene_control"]["custom_backup"], true);
        self.frames(|s| s.primary >= 10 && s.audio_samples > 0)
            .await;
    }
    async fn frames(&self, check: impl Fn(Stats) -> bool) {
        let deadline = Instant::now() + Duration::from_secs(15);
        while !self.receivers.iter().all(|r| check(r.read())) {
            assert!(
                Instant::now() < deadline,
                "room {} receiver state timed out: {:?}",
                self.slot,
                self.stats()
            );
            sleep(Duration::from_millis(60)).await;
        }
    }
    fn stats(&self) -> [Stats; 2] {
        [self.receivers[0].read(), self.receivers[1].read()]
    }
    async fn console(&self) -> Value {
        let s = self
            .request(json!({"operation":"console","id":self.show}))
            .await;
        assert_eq!(s["generation"], 1);
        assert_eq!(s["delivery"].as_array().unwrap().len(), 2);
        for lane in s["delivery"].as_array().unwrap() {
            assert_eq!(lane["state"], "sending");
        }
        s
    }
    async fn denied(&self, foreign: &Room<'_>) {
        for op in [
            json!({"operation":"runs","id":foreign.show}),
            json!({"operation":"console","id":foreign.show}),
            json!({"operation":"live_cue","id":foreign.show,"generation":1,"request_id":"a".repeat(32),"cue":{"kind":"interrupt"}}),
        ] {
            assert_eq!(
                call(self.client, self.api, &self.f.token, op).await.0,
                StatusCode::NOT_FOUND
            );
        }
    }
    async fn send(&self, seq: u64, cue: Value, done: impl Fn(&Value, &Value) -> bool) -> Value {
        let op = json!({"operation":"live_cue","id":self.show,"generation":1,"request_id":format!("{seq:032x}"),"cue":cue});
        let receipt = self.request(op.clone()).await["requests"][0]["id"].clone();
        assert!(receipt.is_number());
        assert_eq!(self.request(op).await["requests"][0]["id"], receipt);
        loop {
            let status = self.console().await;
            let last = &status["requests"][0];
            assert_eq!(last["id"], receipt);
            assert!(
                matches!(
                    last["state"].as_str(),
                    Some("queued" | "claimed" | "accepted")
                ),
                "cue rejected: {}",
                last["state"]
            );
            if last["state"] == "accepted" && done(&status, &receipt) {
                return status;
            }
            sleep(Duration::from_millis(120)).await;
        }
    }
    async fn switch(&self, seq: u64, backup: bool) {
        let current = self.console().await;
        let prev = current["scene_control"]["revision"].as_u64().unwrap();
        let result = self
            .send(
                seq,
                json!({"kind":"switch_scene","expected":prev,"backup":backup}),
                |state, id| {
                    let p = &state["scene_control"];
                    p["pending"] == false && p["receipt"] == *id && p["backup"] == backup
                },
            )
            .await;
        assert_eq!(result["scene_control"]["revision"], prev + 1);
        self.frames(|s| s.on_backup == backup).await;
        sleep(Duration::from_millis(250)).await;
    }
    async fn exercise(&self, round: u64, model: &str) -> Value {
        let seq = 100 + round * 10;
        let start = Instant::now();
        self.switch(seq, true).await;
        self.switch(seq + 1, false).await;
        let previous = self.console().await["turn"].as_u64().unwrap();
        let first = self.stats();
        let speaking=self.send(seq+2,json!({"kind":"speak","text":"这是橙子直播间的插播测试，本次播报会在中途被打断。接下来将请虚拟主持回答一个简短的中文问题。"}),|s,_|{
            s["state"]=="speaking" && s["turn"].as_u64().unwrap()>previous
        }).await;
        let deadline = Instant::now() + Duration::from_secs(10);
        while self
            .stats()
            .iter()
            .zip(first)
            .any(|(s, b)| s.voiced < b.voiced + 4)
        {
            assert!(Instant::now() < deadline, "missing insert");
            sleep(Duration::from_millis(60)).await;
        }
        let voice = speaking["turn"].as_u64().unwrap();
        let interrupt = Instant::now();
        let cancelled = self
            .send(seq + 3, json!({"kind":"interrupt"}), |s, _| {
                s["turn"].as_u64().unwrap() > voice && s["state"] == "cancelled"
            })
            .await;
        self.frames(|s| s.quiet_samples >= 19200).await;
        let quiet_ms = interrupt.elapsed().as_millis();
        let held = self.stats();
        let ask = Instant::now();
        let answer=self.send(seq+4,json!({"kind":"ask","model":model,"question":"请用一句简短的中文欢迎今天来直播间的观众。"}),|s,_|{
            s["state"]=="awaiting_review" && s["turn"]!=cancelled["turn"]
        }).await;
        assert!(
            answer["draft"]
                .as_str()
                .is_some_and(|t| !t.trim().is_empty())
        );
        let review_ms = ask.elapsed().as_millis();
        assert_eq!(
            held.map(|s| s.voiced),
            self.stats().map(|s| s.voiced),
            "unreviewed speech reached receiver"
        );
        let turn = &answer["turn"];
        self.send(seq+5,json!({"kind":"review","turn":turn,"text":"欢迎大家来到今天的直播间，祝大家度过愉快的一天。"}),|s,_|s["state"]=="finished"&&s["turn"]==*turn).await;
        self.frames(|s| s.quiet_samples >= 19200).await;
        for (idx, s) in self.stats().iter().enumerate() {
            assert!(s.voiced > held[idx].voiced + 5, "approved answer missing");
            assert_eq!(s.changes, round * 2);
        }
        json!({"room":self.slot,"round":round,"cycle_ms":start.elapsed().as_millis(),
            "interrupt_to_observed_quiet_ms":quiet_ms,"draft_ms":review_ms,"action_count":6,
            "voiced_before":first.map(|s|s.voiced),"voiced_at_review":held.map(|s|s.voiced),
            "receiver":self.stats()})
    }

    async fn stop(&self) {
        for r in &self.receivers {
            r.stopping();
        }
        self.request(json!({"operation":"stop_booking","id":self.show}))
            .await;
        wait_state(self.client, self.api, &self.f, &self.show, "ended").await;
    }
    async fn finish(mut self, root: &Path, rounds: u64, seconds: u64) -> Value {
        let id = self.show.as_i64().unwrap();
        let usage = billing::details(self.client, self.api, &self.f, &self.show).await;
        assert_eq!(usage.len(), 1);
        assert_eq!(usage[0]["rejected"], 0);
        let sample = &usage[0]["sample"];
        assert_eq!(sample["sealed"], true);
        assert_eq!(sample["model_calls"], rounds);
        let mut tracks = vec![];
        let mut frames = 0;
        for (i, receiver) in self.receivers.drain(..).enumerate() {
            let decoded = receiver.finish().await;
            assert_eq!(decoded.changes, 2 * rounds);
            assert!(decoded.primary > decoded.backup && decoded.backup >= rounds * 3);
            let meter = &sample["outputs"][format!("out{i}")];
            assert_eq!(
                meter["frames"], decoded.video,
                "decoded video and billed frames differ"
            );
            assert_eq!(meter["retries"], 0);
            frames += decoded.video;
            tracks.push(
                json!({"receiver":decoded,"publisher":self.links[i].expect_connections(i,1)}),
            );
        }
        let csv = self
            .client
            .post(format!("{}/quality.csv", self.api))
            .bearer_auth(&self.f.token)
            .header(orange_program::resources::GRAPHICS_HEADER, "1")
            .json(&json!({"show":id}))
            .send()
            .await
            .unwrap()
            .error_for_status()
            .unwrap()
            .bytes()
            .await
            .unwrap();
        std::fs::write(root.join(format!("room-{}.csv", self.slot)), &csv).unwrap();
        let quality = orange_program::output_minutes::audit::verify(csv.as_ref()).unwrap();
        assert_eq!(
            (quality.schedule, quality.generations, quality.configured),
            (id, 1, 2)
        );
        assert_eq!(quality.video_frames, frames);
        assert_eq!(
            quality.missing_minutes
                + quality.open_minutes
                + quality.skipped_frames
                + quality.lagged_packets
                + quality.retries,
            0
        );
        assert!(quality.max_video_gap_ms.is_some_and(|ms| ms < 3000));
        assert!(quality.measured_ms >= seconds * 1000 && quality.peak_rss_bytes.is_some());
        assert!(quality.observed_output_ms >= seconds * 1000);
        assert_eq!(quality.process_missing, 0);
        assert!(quality.process_samples > 0);
        let runs = self.request(json!({"operation":"runs","id":id})).await;
        let run = &runs["attempts"][0];
        assert_eq!(
            run["output_quality"]["longest_queue_rise"],
            json!(quality.longest_queue_rise)
        );
        assert_eq!(run["reason"], "ended");
        assert_eq!(run["output_quality"]["video"], json!(quality.final_video));
        let begin = chrono::DateTime::from_timestamp(run["began"].as_i64().unwrap(), 0).unwrap();
        let month = begin.format("%Y-%m").to_string();
        let report = self
            .request(json!({"operation":"usage","room":self.f.room,"month":month}))
            .await;
        let lines = report["lines"].as_array().unwrap();
        assert_eq!(lines.len(), 1);
        let line = &lines[0];
        assert_eq!(line["show"], id);
        assert_eq!(line["coverage"], "complete");
        let programme = sample["programme_frames"].as_u64().unwrap() * 40;
        assert_eq!(line["output_ms"], frames * 40);
        assert_eq!(line["programme_ms"], programme);
        assert_eq!(line["model_calls"], rounds);
        let fen = (programme * 3600 + frames * 40 * 1800 + 1_800_000) / 3_600_000 + rounds * 17;
        assert_eq!(line["cost_fen"], fen);
        json!({"room":self.f.room,"team":self.f.team,"node":usage[0]["node"],"tracks":tracks,"quality":quality,
            "calls":rounds,"programme_ms":programme,"output_ms":frames*40,"cost_fen":fen})
    }
}

async fn cycle(rooms: &[Room<'_>; 2], round: u64, model: &str) -> Value {
    tokio::join!(rooms[0].denied(&rooms[1]), rooms[1].denied(&rooms[0]));
    // Alternate simultaneous load with a negative control. When only
    // one room speaks, neither receiver of the other may hear a sample.
    if !round.is_multiple_of(2) {
        let silent = rooms[1].stats().map(|s| s.voiced);
        let a = rooms[0].exercise(round, model).await;
        assert_eq!(silent, rooms[1].stats().map(|s| s.voiced));
        let silent = rooms[0].stats().map(|s| s.voiced);
        let b = rooms[1].exercise(round, model).await;
        assert_eq!(silent, rooms[0].stats().map(|s| s.voiced));
        return json!([a, b]);
    }
    let (a, b) = tokio::join!(
        rooms[0].exercise(round, model),
        rooms[1].exercise(round, model)
    );
    json!([a, b])
}

fn setting(key: &str, default: u64, allowed: std::ops::RangeInclusive<u64>) -> u64 {
    let n = std::env::var(key)
        .map(|s| s.parse().expect("expected integer seconds"))
        .unwrap_or(default);
    assert!(allowed.contains(&n), "out-of-range {key}");
    n
}

pub(crate) async fn verify(dsn: &str, tmp: &Path) {
    let seconds = setting("ORANGE_TEST_TEAM_SOAK_SECONDS", 0, 60..=86400);
    let interval = setting(
        "ORANGE_TEST_TEAM_CYCLE_SECONDS",
        if seconds >= 1800 { 900 } else { 45 },
        30..=1800,
    );
    let model = std::env::var("ORANGE_TEST_TEAM_MODEL").expect("specify an installed local model");
    assert!(!model.is_empty() && !model.ends_with(":cloud") && !model.ends_with("-cloud"));
    let tools = PathBuf::from(std::env::var_os("FFMPEG_BIN").unwrap());
    let root = PathBuf::from(std::env::var_os("ORANGE_TEST_SCHEDULE_EVIDENCE").unwrap());
    let output = root.join("endurance");
    std::fs::create_dir(&output).unwrap();
    let mut log = std::fs::File::create(output.join("observations.jsonl")).unwrap();
    let (_service, api) = start(dsn);
    let client = Client::builder()
        .no_proxy()
        .timeout(Duration::from_secs(15))
        .build()
        .unwrap();
    let mut a = Room::open(dsn, &client, &api, tmp, &tools, 1, seconds).await;
    let mut b = Room::open(dsn, &client, &api, tmp, &tools, 2, seconds).await;
    assert_ne!(a.f.team, b.f.team);
    assert_ne!(a.f.room, b.f.room);
    tokio::join!(a.start(), b.start());
    let rooms = [a, b];
    let start = Instant::now();
    let initial = rooms.each_ref().map(|r| r.stats());
    let mut last = initial;
    let mut last_at = Duration::ZERO;
    let mut rounds = 0u64;
    let mut samples = 0u64;
    let mut early = false;
    let mut work = Box::pin(cycle(&rooms, 1, &model));
    let mut busy = true;
    let mut active_at = Duration::ZERO;
    let mut ticker = tokio::time::interval(Duration::from_secs(1));
    ticker.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
    loop {
        tokio::select! {
            record=&mut work,if busy=>{
                rounds+=1;
                busy=false;
                writeln!(log,"{}",json!({"elapsed_ms":start.elapsed().as_millis(),"cycle":record})).unwrap();
                log.flush().unwrap();
            }
            _=ticker.tick()=>{
                let elapsed=start.elapsed();
                if output.join("stop.request").exists(){early=true;break}
                if busy {
                    assert!(elapsed-active_at<Duration::from_secs(180),"exercise stalled");
                }else if elapsed.as_secs()>=seconds {
                    break
                }else if elapsed.as_secs()>=rounds*interval && elapsed.as_secs()+25<=seconds{
                    active_at=elapsed;
                    busy=true;
                    work=Box::pin(cycle(&rooms,rounds+1,&model));
                }
                if samples==0 || elapsed-last_at>=Duration::from_millis(4900) {
                    let current=rooms.each_ref().map(|room|room.stats());
                    if samples>0 {
                        for (prior,new) in last.iter().flatten().zip(current.iter().flatten()){
                            assert!(new.video>prior.video&&new.audio_samples>prior.audio_samples,"stalled receiver");
                        }
                    }
                    samples+=1;
                    writeln!(log,"{}",json!({"elapsed_ms":elapsed.as_millis(),"decoded":current})).unwrap();
                    log.flush().unwrap();
                    last_at=elapsed;
                    last=current;
                }
            }
        }
    }
    drop(work);
    let elapsed = start.elapsed().as_millis();
    let end = rooms.each_ref().map(|room| room.stats());
    tokio::join!(rooms[0].stop(), rooms[1].stop());
    assert!(!early, "stopped by operator, partial observations only");
    assert!(rounds > 0 && elapsed >= seconds as u128 * 1000);
    let mut rates = Vec::new();
    for (old, new) in initial.iter().flatten().zip(end.iter().flatten()) {
        let fps = (new.video - old.video) as f64 * 1000. / elapsed as f64;
        assert!(fps >= 23.75, "sustained rate {fps}");
        rates.push(fps);
    }
    let [a, b] = rooms;
    let (a, b) = tokio::join!(
        a.finish(&output, rounds, seconds),
        b.finish(&output, rounds, seconds)
    );
    assert!(a["node"].is_number() && b["node"].is_number());
    assert_ne!(a["node"], b["node"]);
    let summary = json!({"version":env!("CARGO_PKG_VERSION"),"os":std::env::consts::OS,
        "scope":"one host, two logical nodes, two teams, synthetic scenes and local RTMP receivers",
        "physical_hosts":1,"public_platforms":0,"seconds":seconds,"observed_ms":elapsed,
        "receiver_start":initial,"receiver_end":end,
        "isolated_cycles":rounds.div_ceil(2),"simultaneous_cycles":rounds/2,
        "interval_seconds":interval,"cycles_per_room":rounds,"samples":samples,"fps":rates,"rooms":[a,b]});
    std::fs::write(
        output.join("result.json"),
        serde_json::to_vec_pretty(&summary).unwrap(),
    )
    .unwrap();
    println!("Two-team endurance: {rounds} cycles per room, {elapsed} ms, {rates:?} fps");
}
