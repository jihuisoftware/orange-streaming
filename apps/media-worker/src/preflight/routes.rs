//! Review initial output routing using the same per-bus faders and layer
//! priority as the mixer. This does not open capture devices or start playback.
use super::{Config, Report, Warning};
use orange_program::{
    canvas::Canvas,
    mix::Mix,
    preflight::{AudioBus, AudioPlan},
};
use std::collections::BTreeSet;

pub(super) fn review(cfg: &Config, report: &mut Report, has_audio: impl Fn(u32) -> Option<bool>) {
    let defaults = Mix::default();
    let mix = cfg.mix.as_ref().unwrap_or(&defaults);
    let levels = cfg.opening_inputs.audio.apply(mix.levels);
    let scene = cfg.scene.as_ref();
    let tone = cfg.test_pattern.is_some_and(|p| p.tone) || scene.is_some_and(|s| s.tone);
    // The renderer starts only if at least one active canvas shows the avatar.
    // Speech then enters the shared mix, even on outputs hiding that layer.
    let host = cfg.speaking_host().is_some()
        && scene.is_some_and(|s| {
            [Canvas::Landscape, Canvas::Portrait]
                .into_iter()
                .any(|c| (cfg.preview_only() || cfg.has_canvas(c)) && s.shows_host(c))
        });

    let mut clips = scene
        .into_iter()
        .flat_map(|s| s.clips())
        .collect::<Vec<_>>();
    // Players iterates a BTreeMap by layer id, independently of drawing order.
    clips.sort_by_key(|(id, _)| *id);
    let mut tracks = Vec::new();
    for (id, clip) in clips {
        match has_audio(id) {
            Some(true) if clip.audio.gain() != 0 => tracks.push((id, clip)),
            Some(false) if clip.audio.gain() != 0 => report.add(
                "媒体音轨",
                Warning,
                format!("媒体 #{id} 没有音轨，只输出画面"),
            ),
            None => report.add(
                "媒体音轨",
                Warning,
                format!("未能确认媒体 #{id} 的音轨，请回放检查"),
            ),
            _ => {}
        }
    }
    let bus = |index: usize| {
        let channels = [
            levels.routes.stream,
            levels.routes.recording,
            levels.routes.monitor,
        ][index];
        let active = channels.apply(levels);
        if active.mute_all {
            return AudioBus::default();
        }
        let programme = active.programme_audible();
        let mut heard = BTreeSet::new();
        let mut media = vec![];
        if programme {
            for &(id, clip) in &tracks {
                if clip.sends.destinations()[index] && heard.insert(clip.source_key()) {
                    media.push(id);
                }
            }
        }
        AudioBus {
            microphone: mix.microphone.is_some() && active.microphone.gain() > 0,
            system: mix.system.is_some() && active.system.gain() > 0,
            // In the original avatar mode voice occupies the programme bus.
            presenter: if cfg.native.is_some() {
                programme
            } else {
                host && active.presenter.gain() > 0
            },
            tone: tone && programme,
            media,
        }
    };
    let plan = AudioPlan {
        stream: (!cfg.destinations.is_empty()).then(|| bus(0)),
        recording: cfg.recording.as_ref().map(|_| bus(1)),
        monitor: bus(2),
    };

    for (label, output, stream) in [
        ("推流", plan.stream.as_ref(), true),
        ("录像", plan.recording.as_ref(), false),
    ] {
        let Some(out) = output else { continue };
        if out.silent() && !levels.mute_all {
            report.add(
                "声音检查",
                Warning,
                format!("{label}没有可送出的声音。需要声音时，请检查音源、音量和调音台的{label}列"),
            );
        } else if !levels.mute_all && mix.microphone.is_some() && !out.microphone {
            report.add(
                "麦克风路由",
                Warning,
                format!("已选择麦克风，但{label}没有接入麦克风声音"),
            );
        }
        if out.system {
            report.add(
                "系统声音",
                Warning,
                format!("{label}包含系统声音，请检查通知、回声和其他应用的播放"),
            );
        }
        if let Some(scene) = scene {
            for canvas in [Canvas::Landscape, Canvas::Portrait] {
                let enabled = if stream {
                    cfg.destinations
                        .iter()
                        .any(|d| d.canvas.unwrap_or_default() == canvas)
                } else {
                    cfg.recording.as_ref().and_then(|r| r.canvas) == Some(canvas)
                };
                if !enabled {
                    continue;
                }
                let clean = !stream && cfg.clean_canvas() == Some(canvas);
                let visible = |layer: &orange_program::scene::Layer| {
                    let layout = layer.layout(canvas);
                    layout.visible && layout.opacity > 0 && !(clean && layer.overlay)
                };
                // Speech follows the presenter bus across both layouts. The
                // renderer can be active solely for the other canvas.
                if host
                    && out.presenter
                    && !scene.layers.iter().any(|layer| {
                        matches!(layer.input, orange_program::scene::Input::Avatar { .. })
                            && visible(layer)
                    })
                {
                    report.add("隐藏角色仍有声音",Warning,format!(
                        "{}{}未显示虚拟角色，角色发言仍会送出。请核对调音台中的主持音量和发送开关",
                        canvas.label(),label));
                }
                let mut hidden = Vec::new();
                for &(id, clip) in &tracks {
                    if !out.media.contains(&id) || !clip.file.format.video() {
                        continue;
                    }
                    if scene
                        .layers
                        .iter()
                        .any(|layer| layer.id == id && !visible(layer))
                    {
                        hidden.push(format!("#{id}"));
                    }
                }
                if !hidden.is_empty() {
                    report.add(
                        "隐藏画面仍有音轨",
                        Warning,
                        format!(
                            "{}{}中媒体 {} 的画面已隐藏，音轨仍会送出",
                            canvas.label(),
                            label,
                            hidden.join("、")
                        ),
                    );
                }
            }
        }
    }
    if let (Some(stream), Some(recording)) = (&plan.stream, &plan.recording)
        && stream != recording
    {
        report.add(
            "声音去向",
            Warning,
            "推流和录像使用不同的音源，请分别核对两列设置",
        );
    }
    report.audio = Some(plan);
}

#[cfg(test)]
mod tests {
    use super::*;
    use orange_program::{
        mix::Levels,
        scene::{
            Input, Scene,
            media::{Clip, Format, MediaFile},
        },
    };
    use serde_json::json;

    fn config() -> Config {
        serde_json::from_value(json!({
            "listen":"127.0.0.1:0","app":"live","stream_key":"private-ingest",
            "destinations":[{"id":"tall","canvas":"portrait","server":"rtmp://private-server/live","stream_key":"private-stream"}],
            "recording":{"directory":"private-folder","canvas":"landscape","segment_seconds":60},
            "mix":{"microphone":"private-mic","system":"private-system"},
            "test_pattern":{"tone":true}
        })).unwrap()
    }
    fn inspect(config: &Config) -> Report {
        let mut report = Report::default();
        review(config, &mut report, |_| Some(true));
        assert!(!serde_json::to_string(&report).unwrap().contains("private-"));
        report
    }

    #[test]
    fn opening_inputs_filter_every_bus_without_editing_the_saved_levels() {
        let mut cfg = config();
        let levels = cfg.mix.as_ref().unwrap().levels;
        cfg.opening_inputs.audio.microphone = true;
        let plan = inspect(&cfg).audio.unwrap();
        assert_eq!(plan.stream.unwrap().sources(), "系统声音、测试音");
        cfg.opening_inputs.audio.system = true;
        let plan = inspect(&cfg).audio.unwrap();
        for bus in [plan.stream.unwrap(), plan.recording.unwrap(), plan.monitor] {
            assert_eq!(bus.sources(), "测试音");
        }
        assert_eq!(cfg.mix.unwrap().levels, levels);
    }

    #[test]
    fn input_gains_and_all_three_send_columns_are_independent() {
        let mut cfg = config();
        let mut levels = Levels::default();
        levels.routes.stream.microphone = false;
        levels.routes.recording.system = false;
        levels.routes.monitor.programme = false;
        levels.routes.monitor.system = false;
        cfg.mix.as_mut().unwrap().levels = levels;
        let report = inspect(&cfg);
        let plan = report.audio.unwrap();
        assert_eq!(plan.stream.unwrap().sources(), "系统声音、测试音");
        assert_eq!(plan.recording.unwrap().sources(), "麦克风、测试音");
        assert_eq!(plan.monitor.sources(), "麦克风");
        assert!(report.checks.iter().any(|c| c.label == "麦克风路由"));
        assert!(report.checks.iter().any(|c| c.label == "声音去向"));
        levels.microphone.percent = 0;
        levels.system.muted = true;
        levels.programme.percent = 0;
        cfg.mix.as_mut().unwrap().levels = levels;
        let r = inspect(&cfg);
        assert_eq!(r.checks.iter().filter(|c| c.label == "声音检查").count(), 2);
        assert!(r.audio.unwrap().monitor.silent());
        cfg.destinations.clear();
        cfg.mix.as_mut().unwrap().levels = Levels {
            mute_all: true,
            ..Default::default()
        };
        let plan = inspect(&cfg).audio.unwrap();
        assert!(plan.stream.is_none());
        assert!(plan.recording.unwrap().silent() && plan.monitor.silent());
    }

    #[test]
    fn hidden_video_keeps_audio_and_duplicate_files_use_first_eligible_layer_per_bus() {
        let mut cfg = config();
        cfg.mix = None;
        cfg.test_pattern = None;
        let mut scene = Scene::new(1, "private-scene".into());
        let mut clip = Clip::new(MediaFile {
            digest: "d".repeat(64),
            format: Format::Mp4,
        });
        clip.sends.recording = false;
        let a = scene.add(Input::Media { clip: clip.clone() }).unwrap();
        scene.layers[0].portrait.visible = false;
        clip.sends.recording = true;
        let b = scene.add(Input::Media { clip }).unwrap();
        scene.layers.reverse();
        cfg.scene = Some(scene);
        let r = inspect(&cfg);
        let plan = r.audio.unwrap();
        assert_eq!(plan.stream.unwrap().media, [a]);
        assert_eq!(plan.recording.unwrap().media, [b]);
        assert_eq!(plan.monitor.media, [a]);
        assert_eq!(
            r.checks
                .iter()
                .filter(|c| c.label == "隐藏画面仍有音轨")
                .count(),
            1
        );
        let mut r = Report::default();
        review(&cfg, &mut r, |_| Some(false));
        let plan = r.audio.unwrap();
        assert!(plan.stream.unwrap().silent() && plan.recording.unwrap().silent());
        assert_eq!(r.checks.iter().filter(|c| c.label == "媒体音轨").count(), 2);
    }

    #[test]
    fn distinct_excerpts_of_one_asset_match_the_live_mixer() {
        let mut cfg = config();
        cfg.mix = None;
        cfg.test_pattern = None;
        let mut scene = Scene::new(1, "ranges".into());
        let mut clip = Clip::new(MediaFile {
            digest: "a".repeat(64),
            format: Format::Wav,
        });
        let a = scene.add(Input::Media { clip: clip.clone() }).unwrap();
        clip.trim.start_ms = 200;
        let b = scene.add(Input::Media { clip: clip.clone() }).unwrap();
        scene.add(Input::Media { clip }).unwrap();
        cfg.scene = Some(scene);
        let routes = inspect(&cfg).audio.unwrap();
        assert_eq!(routes.recording.unwrap().media, [a, b]);
        assert_eq!(routes.stream.unwrap().media, [a, b]);
    }
    #[test]
    fn clean_recording_excludes_overlay_video_but_warns_only_for_routed_audio() {
        let mut cfg = config();
        cfg.mix = None;
        cfg.test_pattern = None;
        let mut scene = Scene::new(1, "private-test".into());
        let clip = Clip::new(MediaFile {
            digest: "a".repeat(64),
            format: Format::Mp4,
        });
        let id = scene.add(Input::Media { clip }).unwrap();
        scene.layers[0].overlay = true;
        cfg.scene = Some(scene);
        let warnings = |cfg: &Config| {
            inspect(cfg)
                .checks
                .into_iter()
                .filter(|c| c.label == "隐藏画面仍有音轨")
                .map(|c| c.detail)
                .collect::<Vec<_>>()
        };
        assert!(warnings(&cfg).is_empty());
        cfg.recording.as_mut().unwrap().clean = true;
        let details = warnings(&cfg);
        assert_eq!(details.len(), 1);
        assert!(
            details[0].contains("横屏")
                && details[0].contains("录像")
                && details[0].contains(&format!("#{id}"))
        );
        let Input::Media { clip } = &mut cfg.scene.as_mut().unwrap().layers[0].input else {
            unreachable!()
        };
        clip.sends.recording = false;
        assert!(warnings(&cfg).is_empty());
    }

    #[test]
    fn presenter_warning_follows_the_actual_canvas_and_mix() {
        let mut cfg = config();
        cfg.test_pattern = None;
        cfg.scene_host = Some(
            serde_json::from_value(json!({"asset":{"source":"builtin","id":"orange-duck"}}))
                .unwrap(),
        );
        let mut scene = Scene::new(1, "private-show".into());
        scene
            .add(Input::Avatar {
                digest: "a".repeat(64),
            })
            .unwrap();
        scene.layers[0].portrait.opacity = 0;
        cfg.scene = Some(scene);
        let warnings = |cfg: &Config| {
            inspect(cfg)
                .checks
                .into_iter()
                .filter(|c| c.label == "隐藏角色仍有声音")
                .map(|c| c.detail)
                .collect::<Vec<_>>()
        };
        let detail = warnings(&cfg);
        assert_eq!(detail.len(), 1);
        assert!(detail[0].contains("竖屏") && detail[0].contains("推流"));
        cfg.mix.as_mut().unwrap().levels.routes.stream.presenter = false;
        assert!(warnings(&cfg).is_empty());
        cfg.scene.as_mut().unwrap().layers[0].overlay = true;
        cfg.recording.as_mut().unwrap().clean = true;
        let detail = warnings(&cfg);
        assert_eq!(detail.len(), 1);
        assert!(detail[0].contains("录像"));
        cfg.scene_host.as_mut().unwrap().visual_only = true;
        assert!(warnings(&cfg).is_empty());
    }

    #[test]
    fn standalone_avatar_uses_programme_gain_and_scene_avatar_uses_presenter_gain() {
        let mut cfg = config();
        cfg.test_pattern = None;
        cfg.recording = None;
        cfg.native = Some(
            serde_json::from_value(json!({"asset":{"source":"builtin","id":"orange-duck"}}))
                .unwrap(),
        );
        let mut mix = Mix::default();
        mix.levels.routes.stream.programme = false;
        mix.levels.routes.monitor.presenter = false;
        cfg.mix = Some(mix);
        let legacy = inspect(&cfg).audio.unwrap();
        assert!(legacy.stream.unwrap().silent() && legacy.monitor.presenter);
        assert!(legacy.recording.is_none());
        cfg.scene_host = cfg.native.take();
        let mut scene = Scene::new(1, "private-scene".into());
        scene
            .add(Input::Avatar {
                digest: "d".repeat(64),
            })
            .unwrap();
        cfg.scene = Some(scene);
        let plan = inspect(&cfg).audio.unwrap();
        assert!(plan.stream.unwrap().presenter && plan.monitor.silent());
        cfg.scene.as_mut().unwrap().layers[0].portrait.visible = false;
        assert!(inspect(&cfg).audio.unwrap().stream.unwrap().silent());
        cfg.scene.as_mut().unwrap().layers[0].portrait.visible = true;
        cfg.scene_host.as_mut().unwrap().visual_only = true;
        assert!(inspect(&cfg).audio.unwrap().stream.unwrap().silent());
        cfg.scene_host.as_mut().unwrap().visual_only = false;
        cfg.scene.as_mut().unwrap().layers.clear();
        assert!(inspect(&cfg).audio.unwrap().stream.unwrap().silent());
    }
}
