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
    if p.overlap.longest_ms >= FOUR_HOURS_MS {
        "最长发送记录达到 4 小时，仍需核对平台授权与观看证据".into()
    } else {
        format!(
            "最长连续发送记录距 4 小时还差 {}",
            time(FOUR_HOURS_MS - p.overlap.longest_ms)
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
                ui.weak(format!("{} 次发送连接 · 平台有声有画 {} · 音画缺失 {} · 待核验 {} · 受控端有记录 {}",
                    lane.connections,lane.platform_av,lane.platform_incomplete,lane.unchecked,lane.controlled));
            }
        });
    });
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
            duration_ms: FOUR_HOURS_MS + 1,
            longest_ms: FOUR_HOURS_MS - 1,
            periods: 2,
        },
    };
    assert!(description(&pair, 0).contains("00:00:00.001"));
    pair.overlap.longest_ms = FOUR_HOURS_MS;
    assert!(description(&pair, 0).contains("仍需核对"));
    assert!(description(&pair, 1).contains("缺失"));
    pair.distinct_labels = false;
    assert!(description(&pair, 0).contains("未明确"));
    pair.loopback = true;
    assert!(description(&pair, 0).contains("排练"));
}
