//! Camera and screen history. Times refer to capture polls on the programme
//! clock, before source delays and composition.
mod recordings;
use eframe::egui;
use orange_program::scene::capture::{
    Loss,
    health::{Change, Event, Interval},
};
use orange_sessions::CaptureSummary;

fn timestamp(samples: u64) -> String {
    let ms = samples / 48;
    format!(
        "{:02}:{:02}:{:02}.{:03}",
        ms / 3_600_000,
        ms / 60_000 % 60,
        ms / 1000 % 60,
        ms % 1000
    )
}

fn location(kind: Interval, event: &Event) -> String {
    let duration = kind.duration_ms(&event.reading);
    let range = match kind.span(event) {
        Some(span) => format!(
            "节目 {} – {}",
            timestamp(span.start_48k),
            timestamp(span.end_48k)
        ),
        None => "旧记录无起止位置".into(),
    };
    format!("最长{} {duration} ms · {range}", kind.label())
}

fn highlights(capture: &CaptureSummary) -> Vec<String> {
    Interval::ALL
        .into_iter()
        .filter_map(|kind| {
            let event = capture.longest(kind)?;
            let r = event.reading;
            let source = Loss {
                scene: r.scene,
                layer: r.layer,
                source: r.kind,
            }
            .description();
            Some(format!("{} · {source}", location(kind, event)))
        })
        .collect()
}

pub(super) fn show(
    ui: &mut egui::Ui,
    capture: &CaptureSummary,
    lost: u64,
    files: Option<&[orange_sessions::RecordingFile]>,
    review: &mut super::review::Panel,
) {
    if capture.series == 0 && capture.unreadable == 0 {
        return;
    }
    let heading = format!(
        "视频采集复盘 · {} 段 · 中断 {} 次 · 恢复 {} 次",
        capture.series, capture.interruptions, capture.recoveries
    );
    ui.collapsing(heading, |ui| {
        if capture.unfinished > 0 || capture.unreadable > 0 || lost > 0 {
            let warning = format!(
                "{} 段未收到结束汇总，{} 条不可读，场次丢失 {} 条事件。仅汇总已保存的读数。",
                capture.unfinished, capture.unreadable, lost
            );
            ui.colored_label(ui.visuals().warn_fg_color, warning);
        }
        let lines = highlights(capture);
        if !lines.is_empty() {
            ui.horizontal_wrapped(|ui| {
                ui.strong("全场最长区间");
                if ui.small_button("复制采集复盘").clicked() {
                    ui.ctx().copy_text(lines.join("\n"));
                }
            });
            for line in lines { ui.label(line); }
            if let Some(files) = files.filter(|f| !f.is_empty()) {
                ui.collapsing("定位全场最长区间的录像", |ui| {
                    for kind in Interval::ALL {
                        if let Some(event) = capture.longest(kind) {
                            recordings::links(ui, kind, event, files, review);
                        }
                    }
                });
            }
            ui.weak("起止位置按节目时钟标记，时长按本机实际观测计算。采集发生在延迟与合成前，位置不等同于录像文件时间。静态内容也会显示取样未变。");
        }
        if capture.series > capture.latest.len() as u64 {
            ui.weak("下方只显示最近 200 段。请导出诊断查看其余记录。");
        }
        for event in &capture.latest {
            ui.group(|ui| {
                ui.strong(event.reading.label());
                let status = if event.change == Change::End { "已结束观察" } else { "最后读数" };
                ui.label(format!("节目 {} – {} · {status}", timestamp(event.start_48k), timestamp(event.sample_48k)));
                ui.label(event.reading.summary());
                for kind in Interval::ALL {
                    if kind.span(event).is_some() {
                        ui.weak(location(kind, event));
                    }
                }
                if let Some(files) = files.filter(|f| !f.is_empty())
                    && Interval::ALL.into_iter().any(|kind| kind.span(event).is_some())
                {
                    ui.push_id((event.start_48k, event.reading.scene, event.reading.layer), |ui| {
                        ui.collapsing("定位本段录像", |ui| {
                            for kind in Interval::ALL {
                                recordings::links(ui, kind, event, files, review);
                            }
                        });
                    });
                }
                if event.suppressed > 0 {
                    ui.weak(format!("频繁变化中有 {} 次合并记录", event.suppressed));
                }
            });
        }
    });
}

#[test]
fn copy_only_programme_coordinates_from_a_reopened_session() {
    use orange_sessions::{Journal, Launch, record};
    use serde_json::json;
    let dir = tempfile::tempdir().unwrap();
    let spec = Launch {
        id: "e9".repeat(16),
        room_id: 1,
        revision: 1,
        title: "private-title".into(),
        actor_key: "scene".into(),
    };
    let mut journal = Journal::begin(dir.path(), &spec, "scene", "", &[]).unwrap();
    let mut event = json!({
        "start_48k":48000, "sample_48k":144000, "change":"end", "suppressed":0,
        "reading":{
            "scene":3,"layer":4,"kind":"camera","elapsed_ms":2050,"available":true,
            "first_frame_ms":0,"width":1280,"height":720,"polls":51,"available_polls":41,
            "updates":41,"last_update_ms":0,"longest_poll_ms":70,"interruptions":1,
            "recoveries":1,"current_loss_ms":0,"longest_loss_ms":420,"resizes":0,"producer_changes":0,
            "content":{"changes":10,"repeated_updates":0,"near_black":false,"unchanged_ms":0,"black_ms":0,
                "longest_black_ms":520,"longest_unchanged_ms":210}
        },
        "peaks":{
            "loss":{"start_48k":52800,"end_48k":72000},
            "black":{"start_48k":96000,"end_48k":120000},
            "unchanged":{"start_48k":105600,"end_48k":115200}
        }
    });
    let reporter = journal.reporter();
    reporter.observe(&json!({"video_input":event}));
    event["reading"]["layer"] = json!(9);
    event["peaks"]["loss"]["start_48k"] = json!(47000);
    reporter.observe(&json!({"video_input":event}));
    journal.close("operator_stop").unwrap();
    let report = record(dir.path(), 1, &spec.id).unwrap();
    assert_eq!(report.capture.series, 1);
    assert_eq!(report.capture.unreadable, 0);
    assert_eq!(
        highlights(&report.capture),
        [
            "最长中断 420 ms · 节目 00:00:01.100 – 00:00:01.500 · 场景 #3 · 摄像头 #4",
            "最长近黑 520 ms · 节目 00:00:02.000 – 00:00:02.500 · 场景 #3 · 摄像头 #4",
            "最长取样未变 210 ms · 节目 00:00:02.200 – 00:00:02.400 · 场景 #3 · 摄像头 #4",
        ]
    );
    let mut old = report.capture.latest[0];
    old.peaks = None;
    assert_eq!(
        location(Interval::Loss, &old),
        "最长中断 420 ms · 旧记录无起止位置"
    );
}

#[test]
fn programme_positions_use_whole_milliseconds_and_do_not_wrap_at_midnight() {
    assert_eq!(timestamp(47), "00:00:00.000");
    assert_eq!(timestamp(1600), "00:00:00.033");
    assert_eq!(timestamp(48 * 90_061_234), "25:01:01.234");
}
