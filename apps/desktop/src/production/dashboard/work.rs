//! Local frame work and the stages of the slowest observed frame.
use super::{Value, egui};
use orange_program::video::{FrameWork, PeakFrame, Rate};

fn read(programme: &Value) -> Option<(FrameWork, Option<PeakFrame>, Rate)> {
    let work: FrameWork = serde_json::from_value(programme["frame_work"].clone()).ok()?;
    let rate: Rate = serde_json::from_value(programme["profile"]["rate"].clone()).ok()?;
    if work.frames == 0
        || work.frames.checked_sub(1) != programme["frame"].as_u64()
        || work.over_budget > work.frames
    {
        return None;
    }
    let peak = serde_json::from_value::<PeakFrame>(programme["peak_frame"].clone())
        .ok()
        .filter(|p| p.matches(&work));
    Some((work, peak, rate))
}

fn encoder_cost(health: &Value, key: &str) -> Option<String> {
    let timing = &health["timing"];
    let replies = timing["replies"].as_u64()?;
    let late = timing["late"].as_u64()?;
    if replies == 0 || late > replies || (key == "last_late" && late == 0) {
        return None;
    }
    let mark = &timing[key];
    let sample = mark["sample_48k"].as_u64()?;
    let dispatch = mark["dispatch_us"].as_u64()?;
    let encode = mark["encode_us"].as_u64()?;
    let total = dispatch.checked_add(encode)?;
    let label = if key == "last_late" {
        "上次迟到"
    } else {
        "最慢返回"
    };
    let mut detail = format!(
        "{label} · 节目 {:.2} 秒 · 共 {:.2} ms · 调度 {:.2} · 编码 {:.2} ms",
        sample as f64 / 48000.,
        total as f64 / 1000.,
        dispatch as f64 / 1000.,
        encode as f64 / 1000.
    );
    if mark["reused"] != true
        && let Ok(parts) = serde_json::from_value::<[u32; 3]>(mark["phases_us"].clone())
        && parts.into_iter().map(u64::from).sum::<u64>() <= encode
    {
        let [pixels, submit, wait] = parts.map(|n| f64::from(n) / 1000.);
        detail.push_str(&format!(
            " · 像素准备 {pixels:.2} · 提交 {submit:.2} · 等待 {wait:.2} ms"
        ));
    }
    Some(detail)
}

fn static_work(health: &Value) -> Option<String> {
    let timing = &health["timing"];
    let replies = timing["replies"].as_u64()?;
    let reused = timing["reused"].as_u64()?;
    let late = timing["late"].as_u64()?;
    if replies == 0 || reused > replies.checked_sub(late)? {
        return None;
    }
    let mode = match timing["hardware"].as_bool() {
        Some(true) => "硬件编码",
        Some(false) => "软件编码",
        None if reused > 0 || timing["opening"].is_object() => "编码方式未知",
        None => return None,
    };
    let mut detail = format!("{mode} · 重复画面复用 {reused} 帧 · 共完成 {replies} 帧");
    let opening = &timing["opening"];
    if let (Some(frames), Some(us), Some(ready)) = (
        opening["frames"].as_u64(),
        opening["elapsed_us"].as_u64(),
        opening["ready"].as_bool(),
    ) {
        let state = if ready { "已备妥" } else { "未复用" };
        detail.push_str(&format!(
            " · 开场预编码{state} {frames} 帧 / {:.1} ms",
            us as f64 / 1000.
        ));
        if let Some(renders) = opening["renders"]
            .as_u64()
            .filter(|v| *v > 0 && *v <= frames)
        {
            detail.push_str(&format!(" · 开场合成 {renders} 次"));
        }
        if ready && matches!(frames, 25 | 30) && opening["join_frame"].as_u64() == Some(frames / 2)
        {
            detail.push_str(" · 每秒两个接入点");
            if let Some(n) = timing["deferred_joins"]
                .as_u64()
                .filter(|n| *n > 0 && *n <= reused)
            {
                detail.push_str(&format!(" · 等待下一关键帧 {n} 次"));
            }
        }
    }
    if let Some(n) = timing["reentries"]
        .as_u64()
        .filter(|n| *n > 0 && *n <= reused)
    {
        detail.push_str(&format!(" · 从已有关键帧恢复 {n} 次"));
    }
    Some(detail)
}

fn breakdown(ui: &mut egui::Ui, programme: &Value) {
    let Some(items) = programme["encoder_health"].as_array() else {
        return;
    };
    let mut shown = false;
    for item in items {
        let (Some(label), Some(peak)) = (super::encoder_label(item), encoder_cost(item, "peak"))
        else {
            continue;
        };
        shown = true;
        ui.label(format!("{label} · {peak}"));
        if let Some(summary) = static_work(item) {
            ui.weak(summary);
        }
        if let Some(late) = encoder_cost(item, "last_late") {
            ui.weak(format!("迟到返回 {} 次 · {late}", item["timing"]["late"]));
        }
    }
    if shown {
        ui.weak("调度从提交画面算到编码线程接收。编码包含色彩转换和编码器调用。只统计已返回的画面，迟到次数和跳过帧数可能不同。");
    }
}

pub(super) fn show(ui: &mut egui::Ui, programme: &Value) {
    let Some((work, peak, rate)) = read(programme) else {
        return;
    };
    ui.collapsing("逐帧耗时",|ui|{
        let ms=|us:u64|us as f64/1000.;
        ui.label(format!("{} fps · 每帧预算 {:.2} ms · 超时 {} / {} 帧",rate.fps(),1000./f64::from(rate.fps()),work.over_budget,work.frames));
        let n=work.frames as f64;
        ui.label(format!("平均 · 输入 {:.2} · 合成 {:.2} · 输出 {:.2} ms",ms(work.inputs_us)/n,ms(work.composition_us)/n,ms(work.publish_us)/n));
        if let Some(p)=peak{
            ui.label(format!("最慢一帧 · 节目 {:.2} 秒 · 共 {:.2} ms",p.frame as f64/f64::from(rate.fps()),ms(work.peak_us)));
            ui.label(format!("该帧 · 输入 {:.2} · 合成 {:.2} · 输出 {:.2} ms",ms(p.inputs_us),ms(p.composition_us),ms(p.publish_us)));
        }else{ui.label(format!("最长耗时 {:.2} ms",ms(work.peak_us)));}
        if let Some(count)=programme["parallel_video_encoders"].as_u64().filter(|&n|n>0){
            ui.label(format!("附加并行编码器 {count} 路"));
        }
        breakdown(ui,programme);
        ui.weak("本场累计，不含等待下一帧。超时不代表丢帧。输出包含编码等待和本机分发，不代表平台播放。");
    });
}

#[test]
fn static_work_separates_runtime_acceleration_from_reuse() {
    let mut lane = serde_json::json!({"timing":{"replies":26,"late":1}});
    assert!(static_work(&lane).is_none());
    lane["timing"]["reused"] = 25.into();
    assert!(static_work(&lane).unwrap().contains("编码方式未知"));
    lane["timing"]["hardware"] = true.into();
    assert!(
        static_work(&lane)
            .unwrap()
            .contains("硬件编码 · 重复画面复用 25 帧")
    );
    lane["timing"]["hardware"] = false.into();
    assert!(static_work(&lane).unwrap().contains("软件编码"));
    lane["timing"]["opening"] = serde_json::json!({"frames":25,"elapsed_us":324500,"ready":true});
    assert!(
        static_work(&lane)
            .unwrap()
            .contains("开场预编码已备妥 25 帧 / 324.5 ms")
    );
    assert!(!static_work(&lane).unwrap().contains("开场合成"));
    lane["timing"]["opening"]["renders"] = 1.into();
    assert!(static_work(&lane).unwrap().contains("开场合成 1 次"));
    lane["timing"]["opening"]["renders"] = 26.into();
    assert!(!static_work(&lane).unwrap().contains("开场合成"));
    lane["timing"]["opening"]["join_frame"] = 12.into();
    lane["timing"]["deferred_joins"] = 2.into();
    assert!(
        static_work(&lane)
            .unwrap()
            .contains("每秒两个接入点 · 等待下一关键帧 2 次")
    );
    lane["timing"]["deferred_joins"] = 26.into();
    assert!(!static_work(&lane).unwrap().contains("等待下一关键帧"));
    lane["timing"]["opening"]["ready"] = false.into();
    assert!(!static_work(&lane).unwrap().contains("两个接入点"));
    assert!(static_work(&lane).unwrap().contains("开场预编码未复用"));
    lane["timing"]["reentries"] = 2.into();
    assert!(
        static_work(&lane)
            .unwrap()
            .contains("从已有关键帧恢复 2 次")
    );
    lane["timing"]["reentries"] = 26.into();
    assert!(!static_work(&lane).unwrap().contains("从已有关键帧"));
    lane["timing"]["reused"] = 26.into();
    assert!(static_work(&lane).is_none());
}

#[test]
fn encoder_details_require_completed_measurements_and_skip_legacy_snapshots() {
    let mut lane = serde_json::json!({"canvas":"portrait","role":"programme"});
    assert!(encoder_cost(&lane, "peak").is_none());
    let cost = serde_json::json!({"sample_48k":96000,"dispatch_us":2400,"encode_us":51400});
    lane["timing"] = serde_json::json!({"replies":17,"late":0,"peak":cost,"last_late":cost});
    let label = encoder_cost(&lane, "peak").unwrap();
    for expected in ["2.00 秒", "53.80 ms", "调度 2.40", "编码 51.40 ms"] {
        assert!(label.contains(expected));
    }
    assert!(encoder_cost(&lane, "last_late").is_none());
    lane["timing"]["peak"]["phases_us"] = serde_json::json!([100, 1400, 49900]);
    assert!(
        encoder_cost(&lane, "peak")
            .unwrap()
            .contains("等待 49.90 ms")
    );
    lane["timing"]["peak"]["phases_us"] = serde_json::json!([100, 1400, 49901]);
    assert!(!encoder_cost(&lane, "peak").unwrap().contains("像素准备"));
    lane["timing"]["late"] = 1.into();
    assert!(
        encoder_cost(&lane, "last_late")
            .unwrap()
            .contains("上次迟到")
    );
    lane["timing"]["late"] = 18.into();
    assert!(encoder_cost(&lane, "peak").is_none());
}

#[test]
fn different_or_impossible_peak_is_not_displayed() {
    let mut report = serde_json::json!({"frame":1,"profile":{"rate":"fps25"},"frame_work":{"frames":2,"over_budget":1,"inputs_us":5020,"composition_us":10000,"publish_us":32000,"peak_us":45000},"peak_frame":{"frame":0,"inputs_us":5000,"composition_us":9000,"publish_us":31000}});
    assert!(read(&report).unwrap().1.is_some());
    report["peak_frame"]["frame"] = 2.into();
    assert!(read(&report).unwrap().1.is_none());
    report["frame"] = 2.into();
    assert!(read(&report).is_none());
}
