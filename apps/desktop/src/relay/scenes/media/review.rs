//! Browse the verified sidecar and align a cue with a paused local preview.
use eframe::egui;
use orange_capture::player::Players;
use orange_program::scene::subtitles::{Cue, Subtitles};

#[derive(Default)]
pub(super) struct Review {
    source: Option<((u32, u32), String)>,
    number: usize,
    follow: bool,
}
fn stamp(ms: i64) -> String {
    let sign = if ms < 0 { "−" } else { "" };
    format!("{sign}{}", crate::timecode::timestamp(ms.unsigned_abs()))
}

impl Review {
    pub(super) fn show(
        &mut self,
        ui: &mut egui::Ui,
        layer: (u32, u32),
        track: &mut Subtitles,
        items: &[Cue],
        players: &Players,
    ) -> Option<u64> {
        if items.is_empty() {
            return None;
        }
        let mut jump = None;
        if !self
            .source
            .as_ref()
            .is_some_and(|(id, key)| *id == layer && *key == track.file.digest)
        {
            self.source = Some((layer, track.file.digest.clone()));
            self.number = 1;
            self.follow = true;
        }
        ui.collapsing("核对字幕与时间", |ui| {
            let offset = i64::from(track.shift_ms);
            let current = players.displayed_sample(layer.1);
            let playback = players.statuses().into_iter().find(|v| v.layer == layer.1);
            let paused = current.filter(|_| {
                playback
                    .as_ref()
                    .is_some_and(|s| s.paused && !s.buffering && !s.finished && s.error.is_none())
            });
            if self.follow
                && let Some(at) = current
            {
                let time = (at / 48) as i64 - offset;
                self.number =
                    (items.partition_point(|c| i64::from(c.end_ms) <= time) + 1).min(items.len());
            }
            ui.horizontal_wrapped(|ui| {
                ui.checkbox(&mut self.follow, "跟随预览");
                if ui
                    .add_enabled(self.number > 1, egui::Button::new("上一条"))
                    .clicked()
                {
                    self.follow = false;
                    self.number -= 1
                }
                if ui
                    .add(egui::DragValue::new(&mut self.number).range(1..=items.len()))
                    .changed()
                {
                    self.follow = false;
                }
                ui.label(format!("/ {}", items.len()));
                if ui
                    .add_enabled(self.number < items.len(), egui::Button::new("下一条"))
                    .clicked()
                {
                    self.follow = false;
                    self.number += 1
                }
            });
            let cue = &items[self.number - 1];
            let start = i64::from(cue.start_ms) + offset;
            let end = i64::from(cue.end_ms) + offset;
            let active =
                current.is_some_and(|sample| (start..end).contains(&((sample / 48) as i64)));
            ui.label(format!(
                "{} — {} · {}",
                stamp(start),
                stamp(end),
                if active {
                    "当前时段"
                } else {
                    "预览未到此时段或已结束"
                }
            ));
            ui.strong(&cue.text);
            let span = playback.as_ref().and_then(|p| p.source_range());
            let target = span.clone().and_then(|r| cue_target(start, end, r));
            if span.is_some() && target.is_none() {
                ui.colored_label(ui.visuals().warn_fg_color, "本条时间在视频播放区间外。");
            }
            if ui
                .add_enabled(target.is_some(), egui::Button::new("定位到本条字幕"))
                .clicked()
            {
                jump = target;
                self.follow = true;
            }
            let shift = paused.and_then(|sample| cue.align_shift(sample));
            if ui
                .add_enabled(
                    shift.is_some(),
                    egui::Button::new("将本条开始对齐到暂停画面"),
                )
                .clicked()
                && let Some(ms) = shift
            {
                track.shift_ms = ms;
            }
            ui.weak("定位只暂停预览。对齐会调整整条字幕轨，最大偏移为 60 秒。");
        });
        jump
    }
}

fn cue_target(start_ms: i64, end_ms: i64, range: std::ops::Range<u64>) -> Option<u64> {
    let first = (start_ms.max(0) as u64).saturating_mul(48).max(range.start);
    let end = (end_ms.max(0) as u64).saturating_mul(48).min(range.end);
    (first < end).then_some(first)
}

#[test]
fn cue_navigation_clips_shifted_intervals_to_the_selected_video() {
    let span = 48_000..96_000;
    assert_eq!(cue_target(600, 1000, span.clone()), None);
    assert_eq!(cue_target(-120, 1001, span.clone()), Some(48000));
    assert_eq!(cue_target(1350, 2100, span.clone()), Some(64800));
    assert_eq!(cue_target(2000, 2100, span), None);
    assert_eq!(cue_target(-220, -10, 0..5000), None);
}
