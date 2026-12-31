//! Loopback fixture. Generate H.264/AAC first, then alter the FLV envelopes
//! at the publisher so a remuxer cannot silently fix them before our worker.
use super::super::pattern::start_executable;
use super::*;
use bytes::Bytes;
use rml_rtmp::{
    handshake::{Handshake, HandshakeProcessResult, PeerType},
    sessions::{
        ClientSession, ClientSessionConfig, ClientSessionEvent as Event,
        ClientSessionResult as Item, PublishRequestType,
    },
    time::RtmpTimestamp,
};
use std::io::Read;

struct Input {
    stream: TcpStream,
    client: ClientSession,
}

impl Input {
    fn send(&mut self, item: Item) {
        if let Item::OutboundResponse(packet) = item {
            self.stream.write_all(&packet.bytes).unwrap();
        }
    }
    fn open(port: std::net::SocketAddr) -> Self {
        assert!(port.ip().is_loopback());
        let mut stream = TcpStream::connect(port).unwrap();
        stream.set_nodelay(true).unwrap();
        stream
            .set_read_timeout(Some(Duration::from_secs(6)))
            .unwrap();
        stream
            .set_write_timeout(Some(Duration::from_secs(6)))
            .unwrap();
        let mut handshake = Handshake::new(PeerType::Client);
        stream
            .write_all(&handshake.generate_outbound_p0_and_p1().unwrap())
            .unwrap();
        let mut buf = [0; 16384];
        let extra = loop {
            let n = stream.read(&mut buf).unwrap();
            assert!(n > 0);
            match handshake.process_bytes(&buf[..n]).unwrap() {
                HandshakeProcessResult::InProgress { response_bytes } => {
                    stream.write_all(&response_bytes).unwrap()
                }
                HandshakeProcessResult::Completed {
                    response_bytes,
                    remaining_bytes,
                } => {
                    stream.write_all(&response_bytes).unwrap();
                    break remaining_bytes;
                }
            }
        };
        let (client, initial) = ClientSession::new(ClientSessionConfig::new()).unwrap();
        let mut input = Self { stream, client };
        for item in initial {
            input.send(item);
        }
        let req = input.client.request_connection("live".into()).unwrap();
        input.send(req);
        let mut items = input.client.handle_input(&extra).unwrap();
        loop {
            let mut published = false;
            for item in items {
                match item {
                    Item::RaisedEvent(Event::ConnectionRequestAccepted) => {
                        let publish = input
                            .client
                            .request_publishing("unused".into(), PublishRequestType::Live)
                            .unwrap();
                        input.send(publish);
                    }
                    Item::RaisedEvent(Event::PublishRequestAccepted) => published = true,
                    other => input.send(other),
                }
            }
            if published {
                return input;
            }
            let n = input.stream.read(&mut buf).unwrap();
            assert!(n > 0);
            items = input.client.handle_input(&buf[..n]).unwrap();
        }
    }
    fn packet(&mut self, video: bool, stamp: u32, bytes: Vec<u8>) {
        let ts = RtmpTimestamp::new(stamp);
        let data = Bytes::from(bytes);
        let item = if video {
            self.client.publish_video_data(data, ts, false)
        } else {
            self.client.publish_audio_data(data, ts, false)
        };
        self.send(item.unwrap());
    }
    fn finish(mut self) {
        for packet in self.client.stop_publishing().unwrap() {
            self.send(packet);
        }
        self.stream.flush().unwrap();
    }
}

fn sample(file: &Path) {
    let result = tool("ffmpeg")
        .args([
            "-nostdin",
            "-v",
            "error",
            "-f",
            "lavfi",
            "-i",
            "testsrc2=size=320x180:rate=25",
            "-f",
            "lavfi",
            "-i",
            "sine=frequency=735:sample_rate=48000",
            "-t",
            "14",
            "-c:v",
            "libx264",
            "-preset",
            "ultrafast",
            "-g",
            "25",
            "-keyint_min",
            "25",
            "-sc_threshold",
            "0",
            "-bf",
            "0",
            "-c:a",
            "aac",
            "-ar",
            "48000",
            "-f",
            "flv",
            "-n",
        ])
        .arg(file)
        .output()
        .unwrap();
    assert!(result.status.success());
}

fn snapshot(port: &str) -> Value {
    admin(port, json!({"command":"snapshot"}))
}

fn check(path: &Path, original: &[Value], source_audio: &[Value], from: usize) -> Value {
    let video = packets(path, "v");
    let audio = packets(path, "a");
    let kept: Vec<_> = original
        .iter()
        .enumerate()
        .skip(from)
        .filter(|(i, _)| !(75..175).contains(i))
        .map(|(_, p)| p)
        .collect();
    assert_eq!(video.len(), kept.len());
    assert!(video[0]["flags"].as_str().unwrap().contains('K'));
    let start = seconds(kept[0]);
    // A late receiver joins at frame 175. Count exactly the AAC packets
    // remaining after its own start, excluding the deliberate four-second gap.
    let expected_audio: Vec<_> = source_audio
        .iter()
        .filter(|p| {
            let at = seconds(p);
            at >= start && !(8.0..12.0).contains(&at)
        })
        .collect();
    assert!(!expected_audio.is_empty());
    assert_eq!(audio.len(), expected_audio.len(), "AAC at start {start}");
    for (packet, expected) in audio.iter().zip(expected_audio) {
        assert_eq!(packet["data_hash"], expected["data_hash"]);
        assert!((seconds(packet) - seconds(expected) + start).abs() < 0.003);
    }
    for (packet, expected) in video.iter().zip(&kept) {
        assert_eq!(packet["data_hash"], expected["data_hash"]);
        assert!((seconds(packet) - seconds(expected) + start).abs() < 0.003);
        assert_eq!(
            packet["flags"].as_str().unwrap().contains('K'),
            expected["flags"].as_str().unwrap().contains('K')
        );
    }
    let decoded = decode(
        path,
        &[
            "-an",
            "-vf",
            "scale=16:16",
            "-fps_mode",
            "passthrough",
            "-pix_fmt",
            "gray",
            "-f",
            "rawvideo",
        ],
    );
    assert_eq!(decoded.len(), video.len() * 256);
    let pcm = decode(path, &["-vn", "-ac", "1", "-ar", "48000", "-f", "s16le"]);
    assert!(
        pcm.as_chunks::<2>()
            .0
            .iter()
            .any(|p| i16::from_le_bytes(*p).unsigned_abs() > 900)
    );
    json!({"first_source_frame":from,"video":video.len(),"audio":audio.len(),"decoded_samples":pcm.len()/2,
        "matched_key_flags_and_payloads":true})
}

#[test]
#[ignore = "local synthetic AVC publisher, two independent FFmpeg RTMP receivers and packaged media worker"]
fn corrected_idr_and_track_stalls_recover_without_reconnection() {
    for format in ["mp4", "flv"] {
        exercise(format);
    }
}

fn exercise(format: &str) {
    let exe = PathBuf::from(std::env::var_os("ORANGE_TEST_PROGRAM_WORKER").unwrap());
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("reference.flv");
    sample(&file);
    let source = packets(&file, "v");
    let source_audio = packets(&file, "a");
    assert_eq!(source.len(), 350);
    let sockets = [0, 1, 2].map(|_| TcpListener::bind("127.0.0.1:0").unwrap());
    let [input, a, b] = sockets.each_ref().map(|p| p.local_addr().unwrap());
    drop(sockets);
    let mut receivers = [a, b].map(|addr| {
        receiver(
            &format!("rtmp://{addr}/live/test"),
            dir.path(),
            if addr == a { "first" } else { "late" },
        )
    });
    let (mut worker, addr) = start_executable(
        &exe,
        dir.path(),
        json!([
        {"id":"output-1","server":format!("rtmp://{a}/live"),"stream_key":"test"},
        {"id":"output-2","server":format!("rtmp://{b}/live"),"stream_key":"test"}]),
        json!({"session":session(),"listen":input.to_string(),
        "recording":{"directory":dir.path(),"canvas":null,"segment_seconds":60,"container":format}}),
    );
    let enable = |enabled| {
        command(
            &addr,
            json!({"command":"set_enabled","id":"output-2","enabled":enabled}),
        )
    };
    enable(false);
    std::thread::sleep(Duration::from_millis(500));
    let mut sender = Input::open(input);
    wait(&addr, |s| {
        s["destinations"][0]["state"] == "waiting_keyframe"
    });
    let bytes = std::fs::read(&file).unwrap();
    let mut tags = &bytes[13..];
    let mut index = 0;
    let mut stats = vec![];
    let mut header = None;
    let clock = Instant::now();
    while !tags.is_empty() {
        let video = tags[0] == 9;
        let size = u32::from_be_bytes([0, tags[1], tags[2], tags[3]]) as usize;
        let ts = u32::from_be_bytes([tags[7], tags[4], tags[5], tags[6]]);
        let mut data = tags[11..11 + size].to_vec();
        let audio = tags[0] == 8;
        tags = &tags[11 + size + 4..];
        if !(video || audio) {
            continue;
        }
        std::thread::sleep(Duration::from_millis(ts.into()).saturating_sub(clock.elapsed()));
        if video && data[1] == 1 {
            let n = index;
            index += 1;
            let key = n % 25 == 0;
            assert_eq!(data[0] == 23, key);
            if n == 0 {
                continue;
            }
            if n == 25 {
                let s = snapshot(&addr);
                assert_eq!(s["ingest"]["video_ready"], false);
                assert_eq!(s["ingest"]["keyframes"], 0);
                assert_eq!(s["destinations"][0]["state"], "waiting_keyframe");
                assert_eq!(s["recording"]["parts"], 0);
            }
            if n == 90 {
                enable(true);
            }
            if matches!(n, 65 | 166 | 195 | 287 | 340) {
                let s = snapshot(&addr);
                let one = &s["destinations"][0];
                let tracks: orange_program::viewing::Tracks =
                    serde_json::from_value(one["tracks"].clone()).unwrap();
                use orange_program::viewing::Gap;
                let expected = match n {
                    166 => Some(Gap::Video),
                    287 => Some(Gap::Audio),
                    _ => None,
                };
                assert_eq!(tracks.gap(), expected, "frame {n} {tracks:?}");
                let wall:orange_program::room_monitor::Report=serde_json::from_value(command(&addr,
                    json!({"command":"room_monitor","room_id":1,"picture_policy":true,"health":true}))).unwrap();
                assert!(wall.matches(1, ID));
                assert!(wall.frames.is_empty() && wall.alerts.is_none());
                let destination = &wall.outputs[0];
                assert_eq!(destination.connection, one["connection"].as_i64().unwrap());
                assert_eq!(destination.track_gap(0), expected, "overview at {n}");
                assert_eq!(one["state"], "sending");
                assert!(one["progress_age_ms"].as_u64().unwrap() < 500);
                if n == 166 {
                    assert_eq!(s["ingest"]["video_ready"], false);
                    assert_eq!(s["destinations"][1]["state"], "waiting_keyframe");
                }
                stats.push(
                    json!({"at":n,"tracks":tracks,"overview_tracks":destination.tracks,
                    "connection":one["connection"],"ready":s["ingest"]["video_ready"]}),
                );
            }
            if (75..175).contains(&n) && key {
                // Simulate a truncated length-prefixed slice.
                data.truncate(10);
            } else {
                // Invert the container flag without touching a single AVC byte.
                data[0] = if key { 0x27 } else { 0x17 };
            }
        } else if audio {
            if data[1] == 0 {
                header = Some(data.clone());
            } else if (8000..12000).contains(&ts) {
                // Repeated codec configuration must not refresh audio progress.
                if ts % 500 < 22 {
                    sender.packet(false, ts, header.clone().unwrap());
                }
                continue;
            }
        }
        sender.packet(video, ts, data);
    }
    assert_eq!(index, 350);
    let s = wait(&addr, |s| s["ingest"]["video_packets"] == 225);
    let health = &s["ingest"];
    assert_eq!(health["discarded_video_packets"], 124);
    assert_eq!(health["malformed_video_packets"], 4);
    assert_eq!(health["video_tag_corrections"], 225);
    assert_eq!(health["keyframes"], 9);
    assert!(
        stats
            .iter()
            .all(|row| row["connection"] == stats[0]["connection"])
    );
    for (i, n) in [25, 175].into_iter().enumerate() {
        let origin = s["destinations"][i]["source_origin_ms"].as_u64().unwrap();
        assert!(origin.abs_diff((seconds(&source[n]) * 1000.).round() as u64) <= 1);
    }
    sender.finish();
    let stopped = wait(&addr, |s| s["source"] == "idle");
    assert_eq!(stopped["ingest"]["end"], "publisher");
    command(&addr, json!({"command":"shutdown"}));
    wait_exit(&mut worker);
    for child in &mut receivers {
        wait_exit(child);
    }
    let log = orange_sessions::record(&dir.path().join(crate::WORKER_PROFILE), 1, ID).unwrap();
    assert_eq!(log.recordings.len(), 1);
    assert!(log.recordings[0].complete && log.lost == 0);
    assert_eq!(log.outputs.len(), 2);
    assert!(
        log.outputs
            .iter()
            .all(|o| o.connections.total == 1 && o.retries == 0)
    );
    let transitions = log
        .events
        .iter()
        .filter(|(_, _, kind, _)| kind == "track_progress")
        .count();
    assert_eq!(
        transitions, 6,
        "expected one video and two audio gaps, each followed by recovery"
    );
    let count = |text: &str| {
        log.events
            .iter()
            .filter(|(_, _, kind, desc)| kind == "track_progress" && desc.contains(text))
            .count()
    };
    assert_eq!(count("音频发送停顿"), 2);
    assert_eq!(count("视频发送停顿"), 1);
    assert_eq!(count("均已恢复"), 3);
    let mut exported = Vec::new();
    orange_sessions::export(
        &dir.path().join(crate::WORKER_PROFILE),
        1,
        ID,
        &mut exported,
    )
    .unwrap();
    let safe = String::from_utf8(exported).unwrap();
    assert!(safe.contains("ingest_integrity") && safe.contains("track_progress"));
    for hidden in [
        "127.0.0.1",
        CONTROL_KEY,
        "stream_key",
        "rtmp://",
        "reference.flv",
    ] {
        assert!(!safe.contains(hidden));
    }
    assert!(
        log.events
            .iter()
            .any(|(_, _, k, n)| k == "ingest_integrity" && n.contains("225") && n.contains("124"))
    );
    let review = log.trial.as_ref().unwrap();
    assert_eq!(review.lanes.len(), 2);
    let pair = &review.pairs[0];
    let av = pair.av_overlap.as_ref().unwrap();
    // The second publisher joins after the video outage but before the
    // audio outage. The ordinary byte counter stays live throughout.
    assert_eq!(pair.overlap.periods, 1);
    assert_eq!(av.periods, 2);
    assert!(av.duration_ms + 3000 < pair.overlap.duration_ms);
    let intervals: Vec<Value> = safe
        .lines()
        .map(|s| serde_json::from_str::<Value>(s).unwrap())
        .filter(|v| v["type"] == "track_send_interval")
        .collect();
    assert_eq!(intervals.len(), 7);
    let first = check(&dir.path().join("first.flv"), &source, &source_audio, 25);
    let late = check(&dir.path().join("late.flv"), &source, &source_audio, 175);
    for (i, receiver) in [&first, &late].into_iter().enumerate() {
        let tracks = review.lanes[i].tracks.as_ref().unwrap();
        assert_eq!(tracks.breaks, [2, 1][i]);
        assert_eq!(tracks.simultaneous.periods, [3, 2][i]);
        assert_eq!(receiver["video"], tracks.video.packets);
        assert_eq!(receiver["audio"], tracks.audio.packets);
        for gap in &tracks.recent_breaks {
            let duration = gap.resumed_ms - gap.last_ms;
            assert!((3500..=4600).contains(&duration), "gap {duration}");
        }
        for track in ["video", "audio"] {
            let packets: u64 = intervals
                .iter()
                .filter(|v| v["destination"] == format!("output-{}", i + 1) && v["track"] == track)
                .map(|v| v["stats"]["packets"].as_u64().unwrap())
                .sum();
            assert_eq!(receiver[track], packets);
        }
    }
    let report = json!({"version":env!("CARGO_PKG_VERSION"),"os":std::env::consts::OS,
        "intervals":intervals,"review":review,
        "container":format,"input_frames":350,"not_submitted":1,"corrected":225,"skipped":124,"malformed":4,"accepted_idrs":9,"diagnostics_checked":true,
        "track_events":transitions,"observations":stats,"retries":0,"connections_per_target":1,
        "local":check(Path::new(&log.recordings[0].path),&source,&source_audio,25),
        "first":first,"late":late});
    println!("AVC recovery {report}");
}
