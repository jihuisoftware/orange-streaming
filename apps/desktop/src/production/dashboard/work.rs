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
        ui.weak("本场累计，不含等待下一帧。超时不代表丢帧。输出包含编码等待和本机分发，不代表平台播放。");
    });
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
