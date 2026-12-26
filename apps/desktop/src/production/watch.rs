//! Platform results are manual observations scoped to one local connection.
//! Never infer successful playback from an RTMP acknowledgement or local receiver.
pub(crate) mod continuity;
use eframe::egui;
use orange_program::viewing::{Gap, Tracks};
use orange_program::viewing::{Observation, Receiver, current_connection};
use serde::Deserialize;
use serde_json::Value;

pub(super) fn connection(d: &Value) -> Option<i64> {
    current_connection(
        d["enabled"] == true,
        d["state"].as_str()?,
        d["connection"].as_i64()?,
        d["progress_age_ms"].as_u64(),
    )
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Status {
    Disabled,
    Waiting,
    Pending,
    Interrupted(Gap),
    Observed { picture: bool, sound: bool },
}
impl Status {
    fn label(self) -> &'static str {
        match self {
            Self::Disabled => "已停用",
            Self::Waiting => "等待发送",
            Self::Pending => "待核验",
            Self::Interrupted(Gap::Audio) => "音频发送停顿",
            Self::Interrupted(Gap::Video) => "视频发送停顿",
            Self::Interrupted(Gap::Both) => "发送停顿",
            Self::Observed {
                picture: true,
                sound: true,
            } => "音画正常",
            Self::Observed {
                picture: true,
                sound: false,
            } => "无声音",
            Self::Observed {
                picture: false,
                sound: true,
            } => "无画面",
            Self::Observed {
                picture: false,
                sound: false,
            } => "无音画",
        }
    }
    fn problem(self) -> bool {
        matches!(
            self,
            Self::Interrupted(_)
                | Self::Observed { picture: false, .. }
                | Self::Observed { sound: false, .. }
        )
    }
}

pub(super) struct Route<'a> {
    pub number: usize,
    pub id: &'a str,
    pub data: &'a Value,
    pub connection: i64,
    pub observations: Vec<Observation>,
    pub status: Status,
}

pub(super) fn routes(snapshot: &Value) -> Vec<Route<'_>> {
    let mut routes = Vec::new();
    for (i, d) in snapshot["destinations"]
        .as_array()
        .into_iter()
        .flatten()
        .enumerate()
    {
        let id = d["destination"].as_str().unwrap_or_default();
        let number = id
            .strip_prefix("target-")
            .and_then(|n| n.parse::<usize>().ok())
            .filter(|n| (1..=16).contains(n))
            .unwrap_or(i + 1);
        let connection = connection(d).unwrap_or_default();
        let mut observations: Vec<Observation> = Vec::new();
        if connection > 0 && snapshot["session_id"].is_string() {
            // Local session journals have a single generation. Keep the
            // highest committed sequence per receiver regardless of order.
            for row in d["viewing"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|v| Observation::deserialize(v).ok())
                .filter(|row| {
                    row.generation == 1
                        && row.sequence > 0
                        && row.check.valid()
                        && row.check.destination == id
                        && row.check.connection == connection
                })
            {
                if let Some(old) = observations
                    .iter_mut()
                    .find(|o| o.check.receiver == row.check.receiver)
                {
                    if old.sequence < row.sequence {
                        *old = row;
                    }
                } else {
                    observations.push(row);
                }
            }
        }
        let status = if d["enabled"] == false {
            Status::Disabled
        } else if connection <= 0 {
            Status::Waiting
        } else if let Some(gap) = d
            .get("tracks")
            .and_then(|v| Tracks::deserialize(v).ok())
            .and_then(Tracks::gap)
        {
            Status::Interrupted(gap)
        } else if let Some(o) = observations
            .iter()
            .find(|o| o.check.receiver == Receiver::PlatformPlayer)
        {
            Status::Observed {
                picture: o.check.picture,
                sound: o.check.sound,
            }
        } else {
            Status::Pending
        };
        routes.push(Route {
            number,
            id,
            data: d,
            connection,
            observations,
            status,
        });
    }
    routes.sort_by_key(|r| r.number);
    routes
}

pub(super) fn headline(routes: &[Route<'_>]) -> Option<(String, bool)> {
    let mut good = 0;
    let mut problem = 0;
    let mut pending = 0;
    let mut audio = 0;
    let mut video = 0;
    for row in routes {
        match row.status {
            Status::Disabled | Status::Waiting => continue,
            Status::Interrupted(Gap::Video) => video += 1,
            Status::Interrupted(Gap::Audio) => audio += 1,
            Status::Pending => pending += 1,
            status if status.problem() => problem += 1,
            _ => good += 1,
        }
    }
    if good + problem + pending + audio + video == 0 {
        return None;
    }
    let mut parts = Vec::new();
    if video > 0 {
        parts.push(format!("视频发送停顿 {video}"));
    }
    if audio > 0 {
        parts.push(format!("音频发送停顿 {audio}"));
    }
    if problem > 0 {
        parts.push(format!("音画异常 {problem}"));
    }
    if pending > 0 {
        parts.push(format!("待核验 {pending}"));
    }
    if good > 0 {
        parts.push(format!("音画正常 {good}"));
    }
    Some((
        format!("平台核验 · {}", parts.join(" · ")),
        problem + audio + video > 0,
    ))
}

pub(super) fn links(ui: &mut egui::Ui, routes: &[Route<'_>]) -> Option<usize> {
    let mut selected = None;
    if routes.is_empty() {
        return None;
    }
    ui.group(|ui| {
        if let Some((headline, warn)) = headline(routes) {
            if warn {
                ui.colored_label(ui.visuals().warn_fg_color, headline);
            } else {
                ui.strong(headline);
            }
        } else {
            ui.strong("平台核验 · 暂无正在发送的连接");
        }
        ui.weak(
            "发送停顿来自本机数据，其余音画结果取当前连接的最近一次人工核验。重连后请重新核验。",
        );
        if routes.len() > 1 {
            ui.horizontal_wrapped(|ui| {
                for row in routes {
                    let mut label = egui::RichText::new(format!(
                        "目标 {} · {}",
                        row.number,
                        row.status.label()
                    ));
                    if row.status.problem() {
                        label = label.color(ui.visuals().warn_fg_color);
                    }
                    if ui
                        .small_button(label)
                        .on_hover_text("定位到该目标的发送详情和观看记录")
                        .clicked()
                    {
                        selected = Some(row.number);
                    }
                }
            });
        }
    });
    selected
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn single_track_stalls_take_priority_over_a_previous_platform_check() {
        let mut out = output(1);
        out["viewing"] = json!([observation(1, 1, Receiver::PlatformPlayer, true)]);
        let mut state = json!({"session_id":"test","destinations":[out]});
        for (v, a, expected) in [(20, 3400, Gap::Audio), (3200, 0, Gap::Video)] {
            state["destinations"][0]["tracks"] =
                json!({"video_age_ms":v,"audio_age_ms":a,"elapsed_ms":4000});
            let list = routes(&state);
            assert_eq!(list[0].status, Status::Interrupted(expected));
            assert_eq!(list[0].observations.len(), 1);
            let (title, warning) = headline(&list).unwrap();
            assert!(warning && title.contains("发送停顿") && !title.contains("音画正常"));
        }
        state["destinations"][0]["tracks"]["video_age_ms"] = 5.into();
        assert!(matches!(
            routes(&state)[0].status,
            Status::Observed {
                picture: true,
                sound: true
            }
        ));
    }
    fn output(n: usize) -> Value {
        json!({"destination":format!("target-{n}"),"enabled":true,"state":"sending",
            "connection":5,"progress_age_ms":3000,"viewing":[]})
    }
    fn observation(n: usize, sequence: i64, receiver: Receiver, sound: bool) -> Value {
        json!({"generation":1,"at_utc":"2026-01-01 00:00:00","sequence":sequence,
        "check":{"destination":format!("target-{n}"),"connection":5,"request_id":format!("{sequence:032x}"),
            "receiver":receiver,"picture":true,"sound":sound}})
    }

    #[test]
    fn latest_platform_result_is_scoped_to_the_current_sender_and_separate_from_local_checks() {
        let platform = Receiver::PlatformPlayer;
        let controlled = Receiver::ControlledReceiver;
        let mut s = json!({"session_id":"test","destinations":[output(10),output(2),output(1)]});
        let d = &mut s["destinations"];
        d[0]["viewing"] = json!([
            observation(10, 4, controlled, true),
            observation(10, 3, platform, false),
            observation(10, 1, platform, true)
        ]);
        d[1]["viewing"] = json!([
            observation(2, 5, controlled, true),
            observation(1, 6, platform, true)
        ]);
        d[2]["viewing"] = json!([observation(1, 6, platform, true)]);
        let rows = routes(&s);
        assert_eq!(
            rows.iter().map(|r| r.number).collect::<Vec<_>>(),
            [1, 2, 10]
        );
        assert_eq!(rows[2].status.label(), "无声音");
        assert_eq!(rows[2].observations.len(), 2);
        assert_eq!(rows[1].status, Status::Pending);
        assert_eq!(
            headline(&rows),
            Some(("平台核验 · 音画异常 1 · 待核验 1 · 音画正常 1".into(), true))
        );
        assert!(super::super::dashboard::headline(&s).1);
        s["destinations"][0]["connection"] = 6.into();
        s["destinations"][1]["enabled"] = false.into();
        s["destinations"][2]["progress_age_ms"] = 3001.into();
        let rows = routes(&s);
        assert!(rows.iter().all(|row| row.observations.is_empty()));
        assert_eq!(headline(&rows), Some(("平台核验 · 待核验 1".into(), false)));
        assert_eq!(rows[0].status, Status::Waiting);
        assert_eq!(rows[1].status, Status::Disabled);
        assert_eq!(rows[2].status, Status::Pending);
        s["destinations"][0]["progress_age_ms"] = Value::Null;
        assert!(headline(&routes(&s)).is_none());
    }

    #[test]
    fn jump_to_tenth_target_in_narrow_studio_only_navigates() {
        let s = json!({"session_id":"test","destinations":(1..=16).rev().map(output).collect::<Vec<_>>()});
        let rows = routes(&s);
        let ctx = egui::Context::default();
        let mut selected = None;
        let mut draw = |events| {
            ctx.run(
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(355., 760.),
                    )),
                    events,
                    ..Default::default()
                },
                |ctx| {
                    egui::CentralPanel::default().show(ctx, |ui| {
                        if let Some(n) = links(ui, &rows) {
                            selected = Some(n);
                        }
                    });
                },
            )
        };
        draw(vec![]);
        let mut buttons = Vec::new();
        for shape in draw(vec![]).shapes {
            if let egui::Shape::Text(t) = shape.shape
                && t.galley.job.text.starts_with("目标 ")
            {
                let rect = t.visual_bounding_rect();
                assert!(rect.right() <= 355. && rect.bottom() <= 760.);
                buttons.push((t.galley.job.text.clone(), rect.center()));
            }
        }
        assert_eq!(buttons.len(), 16);
        assert_eq!(buttons[9].0, "目标 10 · 待核验");
        let pos = buttons[9].1;
        let press = |pressed| egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: Default::default(),
        };
        draw(vec![egui::Event::PointerMoved(pos), press(true)]);
        draw(vec![press(false)]);
        assert_eq!(selected, Some(10));
    }
}
