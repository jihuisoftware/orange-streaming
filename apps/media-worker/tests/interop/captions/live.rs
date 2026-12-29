//! Observe on-air restyling by decoding actual receiver and recorder files.
//! The speaker is in the centre. Both caption regions use a paper panel.
use super::*;
use orange_program::captions::live::{Edit, Settings, Status};

pub(super) struct Trial<'a> {
    pub root: &'a Path,
    pub child: Process,
    pub addr: String,
    pub sinks: [Process; 2],
    pub profile: Profile,
    pub clean: bool,
}

fn state(v: &Value) -> Status {
    let current: Status = serde_json::from_value(v["live_captions"].clone()).unwrap();
    assert!(current.valid());
    current
}
fn send(addr: &str, expected: u64, settings: Settings) -> u64 {
    let command = json!({"command":"live_captions","session_id":ID,"edit":Edit{expected,settings}});
    assert_eq!(
        admin(addr, command.clone())["caption_revision"],
        expected + 1
    );
    assert_eq!(admin(addr, command)["error"], "caption layout changed");
    let applied = wait(addr, |s| {
        let v = state(s);
        !v.pending && v.revision == expected + 1 && v.active == settings
    });
    let at = state(&applied).sample_48k.unwrap();
    assert_eq!(applied["rundown"]["state"], "playing");
    std::thread::sleep(Duration::from_millis(690));
    at
}

impl Trial<'_> {
    pub fn run(mut self, id: &str, before: &Value, layout: Layout) -> Value {
        let addr = &self.addr;
        let original = Settings::launch(layout);
        let prior = state(before);
        assert_eq!(prior.revision, 0);
        assert_eq!(prior.original, original);
        assert_eq!(prior.active, original);
        let mut first = original;
        first.landscape.speech = false;
        first.portrait.style.bottom = 32;
        first.portrait.style.show_title = true;
        first.portrait.style.title_top = 13;
        first.portrait.style.title_size = 34;
        let mut invalid = first;
        invalid.landscape.style.left = 90;
        let bad = |session: &str, settings: Settings| {
            admin(
                addr,
                json!({"command":"live_captions","session_id":session,"edit":Edit{expected:0,settings}}),
            )
        };
        assert_eq!(bad("different", first)["error"], "stale session");
        assert_eq!(bad(ID, invalid)["error"], "caption layout changed");
        assert_eq!(bad(ID, original)["error"], "caption layout changed");
        let mut second = first;
        second.landscape.speech = true;
        second.landscape.style.show_title = false;
        second.landscape.style.bottom = 34;
        second.landscape.style.size = 44;
        second.landscape.style.left = 19;
        second.portrait.speech = false;
        let mut hidden = second;
        hidden.hide();
        let changes = [first, second, hidden, original];
        let times = std::array::from_fn::<_, 4, _>(|i| send(addr, i as u64, changes[i]));
        let after = admin(addr, json!({"command":"snapshot"}));
        assert_eq!(state(&after).active, original);
        assert_eq!(state(&after).original, original);
        assert_eq!(before["recording"]["run"], after["recording"]["run"]);
        assert_eq!(before["scene"]["version"], after["scene"]["version"]);
        assert!(
            after["rundown"]["cursor_samples"].as_u64().unwrap()
                > before["rundown"]["cursor_samples"].as_u64().unwrap() + 96000
        );
        assert_eq!(
            admin(addr, json!({"command":"shutdown","session_id":ID}))["stopping"],
            true
        );
        wait_exit(&mut self.child);
        let mut outputs = vec![];
        for (i, sink) in self.sinks.iter_mut().enumerate() {
            wait_exit(sink);
            let name = ["wide", "tall"][i];
            let get = |v: &Value| {
                v["destinations"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .find(|d| d["destination"] == name)
                    .unwrap()
                    .clone()
            };
            let a = get(before);
            assert_eq!(a["connection"], get(&after)["connection"]);
            outputs.push(measure_live(
                &self.root.join(format!("out{i}.flv")),
                a["source_origin_ms"].as_u64().unwrap(),
                &self.profile,
                i == 1,
                false,
                times,
            ));
        }
        let db = self.root.join(crate::WORKER_PROFILE).join("SceneStudio");
        let history = orange_sessions::record(&db, 1, ID).unwrap();
        assert_eq!(history.recordings.len(), 1);
        assert!(history.recordings[0].complete);
        assert_eq!(
            history
                .events
                .iter()
                .filter(|r| r.2 == "caption_layout")
                .count(),
            4
        );
        let mut log = vec![];
        orange_sessions::export(&db, 1, ID, &mut log).unwrap();
        let log = String::from_utf8(log).unwrap();
        assert!(!log.contains("随行水杯") && !log.contains("127.0.0.1"));
        let recorded = measure_live(
            Path::new(&history.recordings[0].path),
            0,
            &self.profile,
            true,
            self.clean,
            times,
        );
        json!({"version":env!("CARGO_PKG_VERSION"),"actor":id,"fps":self.profile.rate.fps(),"clean":self.clean,
            "samples_48k":times,"outputs":outputs,"recording":recorded,"same_connections":true,"same_scene":true,
            "restored":true,"stale_denied":true,"invalid_denied":true,"history_events":4,"redacted":true})
    }
}

fn measure_live(
    file: &Path,
    origin: u64,
    profile: &Profile,
    portrait: bool,
    clean: bool,
    times: [u64; 4],
) -> Value {
    let canvas = if portrait {
        Canvas::Portrait
    } else {
        Canvas::Landscape
    };
    let (w, h) = profile.resolution.size(canvas);
    let (w, h) = (w as usize / 2, h as usize / 2);
    let frames = packets(file, "v");
    let raw = decode(
        file,
        &[
            "-an",
            "-vf",
            &format!("scale={w}:{h}:flags=area"),
            "-fps_mode",
            "passthrough",
            "-pix_fmt",
            "gray",
            "-f",
            "rawvideo",
        ],
    );
    assert_eq!(raw.len(), frames.len() * w * h);
    let step = profile.rate.samples() as u64;
    let mut checked = [0u32; 5];
    let mut speech = [0u32; 5];
    let mut title = [0u32; 5];
    let mut worst = 0;
    let mut previous = None;
    for (pkt, image) in frames.iter().zip(raw.chunks_exact(w * h)) {
        let at =
            (((seconds(pkt) * 1000. + origin as f64) * 48. / step as f64).round() as u64) * step;
        if let Some(last) = previous {
            assert_eq!(at, last + step);
        }
        previous = Some(at);
        if at + 16800 < times[0] || at >= times[3] + 24000 {
            continue;
        }
        let n = times.partition_point(|&v| v <= at);
        let bright = |row: &[u8]| row.iter().filter(|&&v| v >= 215).count() > w / 14;
        let heading = image.chunks_exact(w).take(h * 23 / 100).any(bright);
        let bottom = image
            .chunks_exact(w)
            .enumerate()
            .rev()
            .take(h * 57 / 100)
            .find_map(|(y, row)| bright(row).then_some(y + 1));
        let want_body = !clean
            && if portrait {
                [true, true, false, false, true]
            } else {
                [true, false, true, false, true]
            }[n];
        let want_title = !clean
            && if portrait {
                [false, true, true, false, false]
            } else {
                [true, true, false, false, true]
            }[n];
        assert_eq!(
            (bottom.is_some(), heading),
            (want_body, want_title),
            "at {at}, phase {n} portrait {portrait} clean {clean}"
        );
        if let Some(edge) = bottom {
            let percent = if portrait {
                [76, 68, 0, 0, 76]
            } else {
                [77, 0, 66, 0, 77]
            }[n];
            worst = worst.max(edge.abs_diff(h * percent / 100));
            assert!(worst <= 2, "{edge} vs {percent}% at {at}");
        }
        checked[n] += 1;
        speech[n] += u32::from(bottom.is_some());
        title[n] += u32::from(heading);
    }
    assert!(checked.iter().all(|&v| v >= 7), "{checked:?}");
    let audio = packets(file, "a");
    for pair in audio.windows(2) {
        assert!((0.019..0.024).contains(&(seconds(&pair[1]) - seconds(&pair[0]))));
    }
    let pcm = decode(file, &["-vn", "-ac", "1", "-ar", "48000", "-f", "s16le"]);
    let first = origin * 48 + (seconds(&audio[0]) * 48000.).round() as u64;
    let from = (times[2] - first + 2400) as usize;
    let to = (times[3] - first - 2400) as usize;
    let peak = pcm.as_chunks::<2>().0[from..to]
        .iter()
        .map(|v| i16::from_le_bytes(*v).unsigned_abs())
        .max()
        .unwrap();
    assert!(peak > 500, "speech stopped with captions hidden: {peak}");
    json!({"frames":frames.len(),"audio_packets":audio.len(),"checked":checked,"speech":speech,"title":title,
        "edge_error":worst,"hidden_speech_peak":peak,"portrait":portrait,"clean":clean})
}

#[test]
#[ignore = "local Mandarin voice, packaged workers, two FFmpeg receivers and MP4"]
fn presenter_live_layout_applies_both_views_on_the_same_programme_frame() {
    for (id, rate, size, clean) in [
        ("orange-duck", Rate::Fps25, Resolution::P720, false),
        ("studio-fox", Rate::Fps30, Resolution::P540, true),
    ] {
        let report = super::trial(id, rate, size, Some(clean));
        eprintln!("Live caption evidence {report}");
    }
}
