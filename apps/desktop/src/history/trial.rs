//! Summarise observations without converting a platform tag into a confirmation.
use eframe::egui;
use orange_program::output::Platform;
use orange_sessions::trial::{FOUR_HOURS_MS, Pair, Review};

fn time(ms: u64) -> String {
    let whole = ms / 1000;
    format!(
        "{:02}:{:02}:{:02}.{:03}",
        whole / 3600,
        whole / 60 % 60,
        whole % 60,
        ms % 1000
    )
}
fn description(p: &Pair, lost: u64) -> String {
    if p.loopback {
        return "含本机回环，仅供排练核对".into();
    }
    if !p.distinct_labels {
        return "平台相同或未明确，需人工核对".into();
    }
    if lost > 0 {
        return "观测有缺失，请另核对接收记录".into();
    }
    let Some(coverage) = &p.av_overlap else {
        return "缺少分轨发包记录，无法核对四小时音画时长".into();
    };
    if coverage.longest_ms >= FOUR_HOURS_MS {
        "本机两路音画连续发送已达 4 小时，仍需核对平台授权与观看证据".into()
    } else {
        format!(
            "两路音画最长连续发送距 4 小时还差 {}",
            time(FOUR_HOURS_MS - coverage.longest_ms)
        )
    }
}

pub(super) fn show(ui: &mut egui::Ui, review: Option<&Review>) {
    let Some(review) = review else {
        ui.weak("本场没有逐段发送记录，无法计算同时发送时长。");
        return;
    };
    ui.group(|ui|{
        ui.strong("试播复盘 · 本机发送记录");
        if review.lost_observations>0 {
            ui.colored_label(ui.visuals().warn_fg_color,format!(
                "历史缺失 {} 条观测，以下记录可能不完整。",review.lost_observations));
        }
        ui.weak(format!("只计同一连接两次发送进度之间的时间。超过 {} 秒未更新、停推或重连时分段。实际播放请核对观看端。",review.max_gap_ms/1000));
        ui.weak("音画同时发送按有效音频包和视频包各自的首末时间取交集。静音编码仍有音频包，发包不代表平台播放正常。");
        if let Some(best)=review.pairs.first(){
            pair(ui,best,review.lost_observations);
        }
        if review.pairs.len()>1 {
            ui.collapsing(format!("查看全部 {} 组目标",review.pairs.len()),|ui|{
                egui::ScrollArea::vertical().id_salt("trial-pairs").max_height(260.).show(ui,|ui|{
                    for p in &review.pairs {
                        pair(ui,p,review.lost_observations);
                        ui.separator();
                    }
                });
            });
        }
        ui.collapsing("逐路时长与观看端记录",|ui|{
            ui.weak("按每次连接最后一条平台观察统计。受控接收端单列，单次观察仅代表记录当时。");
            for lane in &review.lanes {
                let tag=if lane.loopback {" · 本机回环"} else if lane.platform==Platform::Custom {" · 平台待确认"}else{""};
                ui.label(format!("{} · {}{tag} · 累计 {} · 最长 {} · {} 段 · 重试 {} 次",
                    lane.id,lane.platform.name(),time(lane.coverage.duration_ms),time(lane.coverage.longest_ms),
                    lane.coverage.periods,lane.retries));
                if let Some(t)=&lane.tracks {
                    ui.push_id(&lane.id,|ui|track_summary(ui,t));
                }else{
                    ui.weak("没有分轨发包记录");
                }
                ui.weak(format!("{} 次发送连接 · 平台有声有画 {} · 音画缺失 {} · 待核验 {} · 受控端有记录 {}",
                    lane.connections,lane.platform_av,lane.platform_incomplete,lane.unchecked,lane.controlled));
            }
        });
    });
}

fn track_summary(ui: &mut egui::Ui, t: &orange_sessions::trial::TrackReview) {
    ui.label(format!(
        "音画同时发送 {} · 最长 {} · {} 段",
        time(t.simultaneous.duration_ms),
        time(t.simultaneous.longest_ms),
        t.simultaneous.periods
    ));
    for (name, track) in [("视频", &t.video), ("音频", &t.audio)] {
        if track.packets == 0 {
            ui.colored_label(
                ui.visuals().warn_fg_color,
                format!("{name}没有有效载荷记录"),
            );
        } else {
            ui.weak(format!(
                "{name} {} 包 · 累计 {} · 最长 {}",
                track.packets,
                time(track.coverage.duration_ms),
                time(track.coverage.longest_ms)
            ));
        }
    }
    if t.breaks > 0 {
        ui.collapsing(
            format!("同一连接内发包中断 {} 次", t.breaks),
            |ui| {
                ui.weak("按恢复时间列出最近 20 次，时间相对本场开始。仅统计已恢复的间隔。");
                for b in &t.recent_breaks {
                    let name = if b.video { "视频" } else { "音频" };
                    ui.label(format!(
                        "连接 {} · {name} {} 至 {} · 相隔 {}",
                        b.connection,
                        time(b.last_ms),
                        time(b.resumed_ms),
                        time(b.resumed_ms - b.last_ms)
                    ));
                }
            },
        );
    }
}

fn pair(ui: &mut egui::Ui, p: &Pair, lost: u64) {
    ui.label(format!(
        "{} 与 {} · 同时发送 {} · 最长连续 {} · {} 段",
        p.left,
        p.right,
        time(p.overlap.duration_ms),
        time(p.overlap.longest_ms),
        p.overlap.periods
    ));
    if let Some(av) = &p.av_overlap {
        ui.label(format!(
            "两路均有音画 {} · 最长连续 {} · {} 段",
            time(av.duration_ms),
            time(av.longest_ms),
            av.periods
        ));
    }
    ui.weak(description(p, lost));
}

#[test]
fn duration_hint_is_never_an_account_or_playback_claim() {
    let mut pair = Pair {
        left: "A".into(),
        right: "B".into(),
        distinct_labels: true,
        loopback: false,
        overlap: orange_sessions::trial::Coverage {
            duration_ms: FOUR_HOURS_MS,
            longest_ms: FOUR_HOURS_MS,
            periods: 1,
        },
        av_overlap: Some(orange_sessions::trial::Coverage {
            duration_ms: FOUR_HOURS_MS + 1,
            longest_ms: FOUR_HOURS_MS - 1,
            periods: 2,
        }),
    };
    assert!(description(&pair, 0).contains("00:00:00.001"));
    pair.av_overlap.as_mut().unwrap().longest_ms = FOUR_HOURS_MS;
    assert!(description(&pair, 0).contains("仍需核对"));
    assert!(description(&pair, 1).contains("缺失"));
    pair.av_overlap = None;
    assert!(description(&pair, 0).contains("无法核对"));
    pair.distinct_labels = false;
    assert!(description(&pair, 0).contains("未明确"));
    pair.loopback = true;
    assert!(description(&pair, 0).contains("排练"));
}
