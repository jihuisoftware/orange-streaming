//! Look up the programme positions within each finished original part.
//! Input content may be delayed, cropped or covered on the recorded canvas.
use super::{Event, Interval, timestamp};
use crate::history::review;
use eframe::egui;
use orange_program::scene::capture::health::Span;
use orange_sessions::RecordingFile;
use std::path::Path;

#[derive(Debug, PartialEq, Eq)]
struct Match {
    run: u64,
    part: u32,
    mp4: bool,
    start: u64,
    end: u64,
    partial: bool,
}

fn locate(file: &RecordingFile, span: Span) -> Option<Match> {
    let clock = file.programme_clock()?;
    let mp4 = match Path::new(&file.path).extension()?.to_str()? {
        "mp4" => true,
        "flv" => false,
        _ => return None,
    };
    let covered = clock.intersection(span, file.duration_ms)?;
    Some(Match {
        run: clock.run,
        part: clock.part,
        mp4,
        start: clock.position(covered.start_48k, mp4)?,
        end: clock.position(covered.end_48k, mp4)?,
        partial: covered != span,
    })
}

pub(super) fn links(
    ui: &mut egui::Ui,
    kind: Interval,
    event: &Event,
    files: &[RecordingFile],
    review: &mut review::Panel,
) {
    let Some(span) = kind.span(event) else { return };
    ui.strong(format!("最长{} · 同时段录像", kind.label()));
    let mut found = false;
    for (index, file) in files.iter().enumerate() {
        let Some(hit) = locate(file, span) else {
            continue;
        };
        found = true;
        ui.horizontal_wrapped(|ui| {
            let canvas = if file.canvas == "portrait" {
                "竖屏"
            } else {
                "横屏"
            };
            let coverage = if hit.partial {
                " · 仅部分重叠"
            } else {
                ""
            };
            let format = if hit.mp4 { "MP4" } else { "FLV" };
            ui.label(format!(
                "录像 #{} · 第 {} 次录制第 {} 段 · {canvas} {format} · {} – {}{coverage}",
                index + 1,
                hit.run,
                hit.part,
                timestamp(hit.start),
                timestamp(hit.end)
            ));
            if hit.mp4 {
                let mut inspect = |ui: &mut egui::Ui, label: &str, at| {
                    if ui.small_button(label).clicked() {
                        review.inspect_segment(ui.ctx(), Path::new(&file.path), at, file.bytes);
                    }
                };
                inspect(ui, "查看起点", hit.start);
                if hit.end != hit.start {
                    inspect(ui, "查看终点", hit.end);
                }
            } else if ui.small_button("复制录像路径").clicked() {
                ui.ctx().copy_text(file.path.clone());
            }
        });
    }
    if !found {
        ui.weak("未找到时钟匹配的完整录像。请核对暂停、清理或旧版记录。");
    }
}

#[test]
fn links_only_cover_saved_native_parts_and_clip_at_the_boundaries() {
    use orange_sessions::RecordingClock;
    let mut file = RecordingFile {
        path: "part.mp4".into(),
        bytes: 3000,
        canvas: "portrait".into(),
        complete: true,
        expired: false,
        kept: false,
        duration_ms: 100,
        clock: Some(RecordingClock {
            run: 2,
            part: 4,
            first_48k: 3200,
            last_48k: 8000,
            step_48k: 1600,
        }),
    };
    let span = Span {
        start_48k: 4800,
        end_48k: 11200,
    };
    let hit = locate(&file, span).unwrap();
    assert_eq!((hit.run, hit.part, hit.start, hit.end), (2, 4, 1600, 4800));
    assert!(hit.mp4 && hit.partial);
    file.path = "part.flv".into();
    let flv = locate(&file, span).unwrap();
    assert!(!flv.mp4);
    assert_eq!(flv.start, 34 * 48);
    file.expired = true;
    assert!(locate(&file, span).is_none());
    file.expired = false;
    file.complete = false;
    assert!(locate(&file, span).is_none());
    file.complete = true;
    file.canvas = "source".into();
    assert!(locate(&file, span).is_none());
    file.canvas = "landscape".into();
    file.clock = None;
    assert!(locate(&file, span).is_none());
}
