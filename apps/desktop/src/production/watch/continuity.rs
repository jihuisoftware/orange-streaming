//! Compare only the current uninterrupted portion. A refreshed UI must never
//! advance this clock on its own or add seconds from a retired connection.
use super::Route;
use eframe::egui;
use orange_program::viewing::{MediaRuns, Tracks};
use serde::Deserialize;
use serde_json::Value;

fn current(d: &Value) -> Option<(u64, u64)> {
    super::connection(d)?;
    let t = Tracks::deserialize(d.get("tracks")?).ok()?;
    fresh(t, MediaRuns::deserialize(d.get("media_runs")?).ok()?)
}

pub(crate) fn fresh(t: Tracks, runs: MediaRuns) -> Option<(u64, u64)> {
    t.video_age_ms?;
    t.audio_age_ms?;
    if t.gap().is_some() {
        return None;
    }
    runs.simultaneous()
}

fn duration(ms: u64) -> String {
    let s = ms / 1000;
    format!("{:02}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60)
}

pub(crate) fn lane(ui: &mut egui::Ui, d: &Value) {
    show_lane(ui, current(d));
}

pub(crate) fn show_lane(ui: &mut egui::Ui, window: Option<(u64, u64)>) {
    if let Some((from, to)) = window {
        ui.weak(format!("本次音画连续发送 {}",duration(to-from)))
            .on_hover_text("以本机写完有效音频包和视频包的时间为准。重连、停推或任一轨间隔超过 3 秒后重新计时。");
    }
}

pub(in crate::production) fn overlaps(routes: &[Route<'_>]) -> Vec<(usize, usize, u64)> {
    let live = routes
        .iter()
        .filter_map(|r| current(r.data).map(|span| (r.number, span)))
        .collect::<Vec<_>>();
    pairs(&live)
}

pub(crate) fn pairs(live: &[(usize, (u64, u64))]) -> Vec<(usize, usize, u64)> {
    let mut pairs = Vec::new();
    for (i, &(left, (a, b))) in live.iter().enumerate() {
        for &(right, (c, d)) in &live[i + 1..] {
            let ms = b.min(d).saturating_sub(a.max(c));
            if ms > 0 {
                pairs.push((left, right, ms));
            }
        }
    }
    pairs.sort_by_key(|x| std::cmp::Reverse(x.2));
    pairs
}

pub(in crate::production) fn show(ui: &mut egui::Ui, routes: &[Route<'_>]) {
    if routes.len() < 2
        || !routes
            .iter()
            .any(|r| r.connection > 0 && r.data["media_runs"].is_object())
    {
        return;
    }
    show_pairs(ui, overlaps(routes));
}

pub(crate) fn show_pairs(ui: &mut egui::Ui, pairs: Vec<(usize, usize, u64)>) {
    let label = |(a, b, ms)| format!("目标 {a} 和 {b} · 音画连续同发 {}", duration(ms));
    if let Some(&best) = pairs.first() {
        ui.label(label(best)).on_hover_text(
            "当前时长最长的两路。按本机四条音视频轨道共同覆盖的时段计算，仍需在各平台核验。",
        );
        if pairs.len() > 1 {
            ui.collapsing(format!("查看 {} 组同发时长", pairs.len()), |ui| {
                egui::ScrollArea::vertical()
                    .id_salt("active-overlaps")
                    .max_height(155.)
                    .show(ui, |ui| {
                        for pair in pairs {
                            ui.label(label(pair));
                        }
                    });
            });
        }
    } else {
        ui.weak("等待两路目标同时发出音频和视频");
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn pair_clock_excludes_stale_hidden_and_restarted_runs() {
        let lane = |id: i64, start: u64, end: u64| {
            let run = |a, b| json!({"first_ms":a,"last_ms":b,"packets":501,"max_gap_ms":40});
            json!({"destination":format!("target-{id}"),"enabled":true,"state":"sending","connection":id,
                "progress_age_ms":3,"tracks":{"elapsed_ms":9000,"video_age_ms":3,"audio_age_ms":22},
                "media_runs":{"video":run(start,end),"audio":run(start+20,end-19)}})
        };
        let mut s = json!({"destinations":[lane(1,0,8200),lane(2,6100,8100),lane(3,4100,9000)]});
        let list = |s: &Value| overlaps(&super::super::routes(s));
        assert_eq!(list(&s), vec![(1, 3, 4061), (1, 2, 1961), (2, 3, 1961)]);
        s["destinations"][1]["tracks"]["audio_age_ms"] = 3001.into();
        assert_eq!(list(&s), vec![(1, 3, 4061)]);
        s["destinations"][0]["enabled"] = false.into();
        assert!(list(&s).is_empty());
        s["destinations"][0] = lane(1, 9010, 9900);
        assert!(list(&s).is_empty());
        s["destinations"][0] = lane(1, 8200, 9900);
        assert_eq!(list(&s), vec![(1, 3, 761)]);
        s["destinations"][2]["media_runs"] = Value::Null;
        assert!(list(&s).is_empty());
    }
}
