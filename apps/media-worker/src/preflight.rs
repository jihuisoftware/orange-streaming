//! Offline probe. No publisher, journal, capture stream or control server is
//! started here. Only bounded, sanitised results go back to the desktop.
mod routes;
#[cfg(target_os = "macos")]
use crate::apple_speech as orange_voice;
use crate::{
    config::Config,
    encode::{AudioEncoder, VideoEncoder},
    rtmp::Message,
    scenes::Prepared,
};
use orange_program::{
    canvas::Canvas,
    preflight::{
        Capacity, Report, Space,
        Status::{Failed, Pass, Warning},
    },
    scene::capture::{Kind, Target},
};
use serde::Deserialize;
use std::{net::TcpListener, time::Duration};

// The envelope also ensures that an older worker which ignores --preflight
// will reject this payload instead of starting the broadcast.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Request {
    preflight: Config,
}

fn matches_target(a: &Target, b: &Target) -> bool {
    match (a, b) {
        (
            Target::Camera {
                group: g,
                stream: s,
                ..
            },
            Target::Camera { group, stream, .. },
        ) => g == group && s == stream,
        _ => a == b,
    }
}
fn devices(cfg: &Config, r: &mut Report) {
    let mut selected = 0;
    if let Some(scene) = &cfg.scene {
        let bound = scene.bindings();
        for kind in [Kind::Window, Kind::Display, Kind::Camera] {
            let mut targets = bound.values().filter(|t| t.kind() == kind).peekable();
            if targets.peek().is_none() {
                continue;
            }
            let label = match kind {
                Kind::Window => "窗口",
                Kind::Display => "显示器",
                Kind::Camera => "摄像头",
            };
            selected += 1;
            #[cfg(windows)]
            if kind == Kind::Window {
                if targets.all(orange_capture::selected_window_available) {
                    r.add(label, Pass, "已核对原窗口身份，实时画面请核对预览");
                } else {
                    r.add(label, Failed, "原窗口已失效或不可见，请重新选择");
                }
                continue;
            }
            if orange_capture::choices(kind).is_ok_and(|list| {
                targets.all(|t| list.iter().any(|item| matches_target(&item.target, t)))
            }) {
                r.add(label, Pass, "已找到所选来源，实时画面请核对预览");
            } else {
                r.add(
                    label,
                    Failed,
                    format!("{label}来源已失效或无法枚举，请重新选择"),
                );
            }
        }
    }
    if let Some(mix) = &cfg.mix {
        use orange_capture::audio::{self, Kind};
        for (label, kind, choice) in [
            ("麦克风", Kind::Microphone, &mix.microphone),
            ("系统声音", Kind::System, &mix.system),
        ] {
            let Some(id) = choice else {
                continue;
            };
            selected += 1;
            if audio::devices(kind).is_ok_and(|list| list.iter().any(|(item, _)| item == id)) {
                r.add(label, Pass, "端点可枚举，尚未开启采集");
            } else {
                r.add(
                    label,
                    Failed,
                    format!("找不到所选{label}设备，请重新选择或关闭该输入"),
                );
            }
        }
        if mix.levels.mute_all {
            r.add("混音", Warning, "全场静音已开启");
        }
    }
    if selected == 0 && cfg.generated() {
        r.add("设备", Pass, "本场未选择采集设备");
    }
}

fn encoders(cfg: &Config) -> Result<(usize, bool, bool), &'static str> {
    let mut text = true;
    let mut video = vec![];
    let outputs = [Canvas::Landscape, Canvas::Portrait]
        .into_iter()
        .filter(|&c| cfg.has_canvas(c))
        .map(|c| (c, cfg.video.clone()))
        .chain(cfg.clean_encoder());
    for (c, profile) in outputs {
        let (w, h) = profile.resolution.size(c);
        let mut enc = VideoEncoder::new(w, h, &profile)
            .map_err(|_| "无法初始化所选 H.264 编码器，请重新读取编码器或降低视频规格")?;
        enc.header().map_err(|_| "无法读取 H.264 配置")?;
        let (image, shown) = cfg.standby.render(c, cfg.video.resolution)?;
        text &= shown;
        let mut idr = false;
        for _ in 0..16 {
            let packets = enc.frame(&image).map_err(|_| "H.264 试编码失败")?;
            if packets
                .iter()
                .any(|m| matches!(m,Message::Video(_,p) if p.starts_with(&[0x17,1])))
            {
                idr = true;
                break;
            }
        }
        if !idr {
            return Err("H.264 编码器没有输出关键帧");
        }
        video.push((enc, image));
    }
    #[cfg(windows)]
    let hardware = video.iter().any(|(enc, _)| enc.hardware());
    #[cfg(not(windows))]
    let hardware = false;
    if hardware {
        // Exercise all requested sessions concurrently. Some drivers accept
        // a second activation and then stop producing on the first one.
        for _ in 0..4 {
            for (enc, image) in &mut video {
                if enc
                    .frame(image)
                    .map_err(|_| "硬件试编码失败，请降低规格或选择系统默认")?
                    .len()
                    != 1
                {
                    return Err("硬件编码器无法在本场全部画幅持续输出");
                }
            }
        }
    }
    let mut audio = AudioEncoder::new().map_err(|_| "无法初始化 AAC 编码器")?;
    audio.header().map_err(|_| "无法读取 AAC 配置")?;
    for _ in 0..8 {
        let packets = audio
            .frame(&vec![0; cfg.video.rate.samples()])
            .map_err(|_| "AAC 试编码失败")?;
        if !packets.is_empty() {
            return Ok((video.len(), text, hardware));
        }
    }
    Err("AAC 编码器没有输出音频")
}

pub fn inspect(raw: &str) -> Report {
    let mut r = Report::default();
    let Ok(Request { preflight: mut cfg }) = serde_json::from_str(raw) else {
        r.add(
            "配置",
            Failed,
            "无法读取检查请求，请确认工作台与媒体进程版本一致",
        );
        return r;
    };
    if let Err(reason) = cfg.validate() {
        let message = match reason {
            "duplicate output endpoint" => "推流目标重复，请检查服务器和推流码",
            "invalid local audio routing" => "音频选择或混音参数无效",
            "invalid programme rundown" | "unapproved material in broadcast snapshot" => {
                "请检查节目单和资料审核状态"
            }
            "定时结束需要有效的本机场次、输出和倒计时时长"
            | "本机备用场景无效，请重新选择不含采集和角色的场景"
            | "开场局部遮挡区域无效，请核对范围、重复项和数量"
            | "已设置横屏开场遮挡，请配置横屏输出或移除该画幅的遮挡"
            | "已设置竖屏开场遮挡，请配置竖屏输出或移除该画幅的遮挡"
            | "开场输入保护需要本机场景、中控和相应调音台"
            | "角色版本与场景不符"
            | "来源中断保护需要本机中控"
            | "备用画面提示语应为 1–24 个可见字符" => reason,
            "视频编码器标识无效"
            | "净版录像需要本机场景和固定的录像画幅"
            | "外部转推不支持净版录像"
            | "视频目标码率应在 500–12000 kbps 之间"
            | "只能为本机播出节目设置视频规格" => reason,
            _ => "请检查房间配置、推流地址、推流码、证书与录像设置",
        };
        r.add("配置", Failed, message);
        return r;
    }
    if cfg.opening_inputs.active() {
        r.add(
            "开场输入保护",
            Warning,
            format!(
                "从开场起保护{}。请核对两种画幅和净版录像。采集仍运行，媒体和主持声音仍可播出。",
                cfg.opening_inputs.summary()
            ),
        );
    }
    if let Some(seconds) = cfg.end_after_secs {
        r.add(
            "定时结束",
            Pass,
            format!(
                "媒体进程就绪后 {} 结束本场全部输出",
                orange_program::end_timer::duration(seconds)
            ),
        );
    }
    if cfg.preview_only() {
        r.add("输出", Failed, "请先选择推流或录像输出");
        return r;
    }
    if let Some(scene) = &mut cfg.scene {
        if scene.bind(std::mem::take(&mut cfg.captures)).is_err() {
            r.add("采集", Failed, "采集图层没有对应来源，请重新选择");
            return r;
        }
        for layer in scene.layers.iter().filter(|l| l.needs_capture()) {
            if let Some([w, h]) = layer.capture_size {
                r.add("采集尺寸锁定",Warning,format!("图层 #{} 要求 {w} × {h}。启动和每帧按实际采集尺寸核对，请先检查预览和遮挡。",layer.id));
            }
        }
        if scene.guards_capture() {
            r.add(
                "来源中断保护",
                Pass,
                "受保护图层缺帧时整场显示备用画面并静音，恢复需人工确认",
            );
        }
    } else if !cfg.captures.is_empty() {
        r.add("采集", Failed, "非场景节目不能绑定画面来源");
        return r;
    }
    r.add(
        "输出",
        Pass,
        if cfg.destinations.is_empty() {
            "仅录制，未使用推流目标".into()
        } else {
            format!(
                "{} 个目标的格式与重复项已核对，未连接平台",
                cfg.destinations.len()
            )
        },
    );
    let ports = TcpListener::bind(cfg.listen).and_then(|input| {
        let control = cfg.control_listen.map(TcpListener::bind).transpose()?;
        Ok((input, control))
    });
    if ports.is_err() {
        r.add(
            "本机端口",
            Failed,
            "本机接收或中控端口已被占用，请检查其他场次",
        );
    } else {
        r.add("本机端口", Pass, "本机端口可用");
    }
    drop(ports);
    let mut capacity = Capacity {
        destinations: cfg.destinations.len() as u8,
        loopback: cfg.destinations.iter().filter(|d| d.loopback()).count() as u8,
        video_kbps: cfg.generated().then_some(cfg.video.bitrate_kbps),
        recording: cfg.recording.as_ref().map(|r| Space {
            usable_bytes: None,
            segment_seconds: r.segment_seconds,
            keep_recent: r.keep_recent,
        }),
    };
    if let Some(rec) = &cfg.recording {
        if let Some(limit) = rec.keep_recent {
            r.add(
                "滚动保留",
                Warning,
                format!("仅保留本次录制最近 {limit} 个完整分段，超出时永久删除旧段"),
            );
        }
        if rec.container == orange_program::recording::Container::Mp4 && !cfg.generated() {
            r.add(
                "MP4 音轨",
                Warning,
                "外部输入需为 H.264 和常用采样率的单声道或双声道 AAC-LC",
            );
        }
        match orange_sessions::storage::check_directory(rec) {
            Ok(Some(bytes)) => {
                let usable = bytes.saturating_sub(rec.reserve_bytes());
                if let Some(space) = &mut capacity.recording {
                    space.usable_bytes = Some(usable);
                }
                r.add(
                    "录像目录",
                    if usable < 1024 * 1024 * 1024 {
                        Warning
                    } else {
                        Pass
                    },
                    format!(
                        "试写成功，扣除预留 {} MiB 后可用 {:.2} GiB",
                        rec.reserve_mib,
                        usable as f64 / 1073741824.
                    ),
                )
            }
            Ok(None) => r.add("录像目录", Warning, "试写成功，无法读取剩余空间"),
            Err(e) => r.add("录像目录", Failed, e),
        }
    }
    r.capacity = Some(capacity);
    if !cfg.generated() {
        r.add("外部输入", Warning, "输入编码和画幅需收到外部节目后确认");
        return r;
    }
    devices(&cfg, &mut r);
    if let Some(scene) = &cfg.local_backup {
        match crate::native::backup::prepare(scene, &cfg.video) {
            Ok(_) => r.add(
                "静音备用场景",
                Pass,
                "已校验备用素材并预载首帧，所有音轨静音",
            ),
            Err(_) => r.add(
                "静音备用场景",
                Failed,
                "请检查备用场景的图片、字体与视频，或改用内置暂停画面",
            ),
        }
    }
    if let Some(scene) = &cfg.scene {
        if scene.mask_count() > 0 {
            r.add(
                "局部遮挡",
                Warning,
                format!(
                    "已设置 {} 处。请核对两种画幅，窗口和内容变化可能移出遮挡范围。",
                    scene.mask_count()
                ),
            );
        }
        match Prepared::assets(scene, &cfg.video) {
            Ok((players, _, _)) => {
                routes::review(&cfg, &mut r, |id| players.prepared_audio(id));
                for p in players.statuses().into_iter().filter(|s| !s.trim.full()) {
                    r.add(
                        "素材播放区间",
                        Pass,
                        format!(
                            "图层 #{} · 原片 {:.3} 至 {:.3} 秒 · 选段 {:.3} 秒{}",
                            p.layer,
                            p.trim.start() as f64 / 48000.,
                            (p.trim.start() + p.duration) as f64 / 48000.,
                            p.duration as f64 / 48000.,
                            if p.repeat { " · 循环" } else { "" }
                        ),
                    );
                }
                r.add(
                    "场景",
                    Pass,
                    format!(
                        "{} 个图层已检查，{} 个媒体来源已预读",
                        scene.layers.len(),
                        scene.clips().count()
                    ),
                );
            }
            Err(_) => r.add(
                "场景",
                Failed,
                "场景加载失败，请检查图片、字幕、字体、媒体文件及播放区间并重新载入",
            ),
        }
    } else {
        routes::review(&cfg, &mut r, |_| None);
    }
    if let Some(host) = cfg.host() {
        let feed = orange_avatar::layer::Feed::open(host.asset.clone(), 320);
        if feed
            .and_then(|f| f.wait_ready(Duration::from_secs(9)))
            .is_ok()
        {
            r.add("形象", Pass, "角色进程已生成首帧");
        } else {
            r.add("形象", Failed, "角色预加载失败，请检查角色版本及渲染进程");
        }
    }
    if let Some(host) = cfg.speaking_host() {
        if host.rundown.show_captions && crate::captions::system_font().is_err() {
            r.add("字幕", Failed, "找不到中文字幕字体，请安装字体或关闭字幕");
        }
        let wanted = host
            .asset
            .content_digest()
            .ok()
            .and_then(|key| host.rundown.presenters.get(key))
            .map_or("", |p| p.voice.id.as_str());
        if orange_voice::installed()
            .is_ok_and(|voices| voices.iter().any(|v| wanted.is_empty() || v.id == wanted))
        {
            r.add("中文语音", Pass, "已找到本场可用音色");
        } else {
            r.add(
                "中文语音",
                Warning,
                "未找到指定中文音色，角色播报可能不可用",
            );
        }
    }
    if let Some(canvas) = cfg.clean_canvas() {
        let extra = if cfg.clean_encoder().is_some() {
            "同画幅推流将增加一路系统默认 H.264 编码。"
        } else {
            "该画幅只录制净版。"
        };
        r.add("净版录像",Warning,format!("{} · 不含信息卡、播报字幕和指定图层。请检查下方画面，声音仍按录像混音发送。{extra}",canvas.label()));
    }
    match encoders(&cfg) {
        Ok((count, text, hardware)) => {
            if !text {
                r.add(
                    "备用画面",
                    Warning,
                    "当前字体不支持提示语，紧急时仅显示暂停图标",
                );
            }
            r.add(
                "编码器",
                Pass,
                format!(
                    "{} · {count} 路编码已生成 H.264 关键帧，AAC 试编码成功{}",
                    cfg.video.description(),
                    if hardware {
                        " · 硬件编码已通过多帧检查"
                    } else {
                        ""
                    }
                ),
            )
        }
        Err(e) => r.add("编码器", Failed, e),
    }
    r
}
