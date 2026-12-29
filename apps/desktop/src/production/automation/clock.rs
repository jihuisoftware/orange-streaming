//! A clock selection is a concrete date and time, never a rolling "next"
//! occurrence. Rebuilding the review after midnight cannot add another day.
use super::{Trigger, egui};
use chrono::{
    DateTime, Duration, FixedOffset, Local, LocalResult, NaiveDate, NaiveDateTime, NaiveTime,
    Offset, TimeZone, Timelike, Utc,
};

#[derive(Default)]
pub(in crate::production) struct Picker {
    day: Option<NaiveDate>,
    text: String,
}
fn parse(text: &str) -> Option<NaiveTime> {
    let value = text.trim();
    if !matches!(value.len(), 5 | 8) || !value.is_ascii() {
        return None;
    }
    let mut fields = value.split(':');
    let number = |s: &str| {
        if s.len() == 2 && s.bytes().all(|b| b.is_ascii_digit()) {
            s.parse::<u32>().ok()
        } else {
            None
        }
    };
    let hour = number(fields.next()?)?;
    let minute = number(fields.next()?)?;
    let second = if let Some(s) = fields.next() {
        number(s)?
    } else {
        0
    };
    if fields.next().is_some() {
        return None;
    }
    NaiveTime::from_hms_opt(hour, minute, second)
}
fn resolve<T: TimeZone>(
    local: LocalResult<DateTime<T>>,
    now: i64,
) -> Result<Trigger, &'static str> {
    let target = match local {
        LocalResult::Single(time) => time,
        LocalResult::Ambiguous(..) => return Err("这个本地时刻会出现两次，请选择其他时间。"),
        LocalResult::None => return Err("本地时区没有这个时刻，请选择其他时间。"),
    };
    let offset = target.offset().fix().local_minus_utc();
    if offset % 60 != 0 {
        return Err("当前时区偏移无法使用。");
    }
    let trigger = Trigger::AtTime {
        unix_seconds: target
            .timestamp()
            .try_into()
            .map_err(|_| "请选择未来时间。")?,
        offset_minutes: (offset / 60) as i16,
    };
    if !trigger.upcoming(now.max(0) as u64) {
        return Err("请选择未来 24 小时内的时刻，已过时间不会自动顺延。");
    }
    Ok(trigger)
}
pub(in crate::production) fn label(trigger: Trigger) -> String {
    if let Trigger::AtTime {
        unix_seconds,
        offset_minutes,
    } = trigger
        && let Ok(seconds) = i64::try_from(unix_seconds)
        && let Some(time) = DateTime::<Utc>::from_timestamp(seconds, 0)
        && let Some(zone) = FixedOffset::east_opt(i32::from(offset_minutes) * 60)
    {
        return format!(
            "{} · {}",
            time.with_timezone(&zone).format("%Y-%m-%d"),
            trigger.label()
        );
    }
    trigger.label()
}
impl Picker {
    pub(in crate::production) fn set(&mut self, datetime: NaiveDateTime) {
        self.day = Some(datetime.date());
        self.text = datetime.format("%H:%M:%S").to_string();
    }
    pub(in crate::production) fn trigger(&self) -> Result<Trigger, &'static str> {
        let day = self.day.ok_or("请先选择日期。")?;
        let time = parse(&self.text).ok_or("请按 24 小时制输入 HH:MM 或 HH:MM:SS。")?;
        resolve(
            Local.from_local_datetime(&day.and_time(time)),
            Local::now().timestamp_millis(),
        )
    }
    pub(in crate::production) fn show(&mut self, ui: &mut egui::Ui) {
        let now = Local::now();
        let local = now.naive_local();
        let today = local.date();
        let minute = local + Duration::seconds(60 - i64::from(now.second()));
        if self.day.is_none() {
            self.set(minute);
        }
        ui.vertical(|ui| {
            ui.horizontal_wrapped(|ui| {
                ui.selectable_value(&mut self.day, Some(today), "今天");
                ui.selectable_value(&mut self.day, today.succ_opt(), "明天");
                ui.add(
                    egui::TextEdit::singleline(&mut self.text)
                        .desired_width(82.)
                        .char_limit(8)
                        .hint_text("HH:MM:SS"),
                );
            });
            ui.horizontal_wrapped(|ui| {
                if ui.button("下一整分").clicked() {
                    self.set(minute);
                }
                if ui.button("下一整点").clicked() {
                    self.set(minute + Duration::minutes((60 - i64::from(minute.minute())) % 60));
                }
                if ui.button("填入 5 秒后").clicked() {
                    self.set(
                        (now + Duration::seconds(if now.nanosecond() == 0 { 5 } else { 6 }))
                            .naive_local(),
                    );
                }
            });
            match self.trigger() {
                Ok(target) => {
                    ui.label(label(target));
                }
                Err(msg) => {
                    ui.colored_label(ui.visuals().warn_fg_color, msg);
                }
            }
            ui.weak("使用本地时区。确认后按上方时刻执行，不从确认时重新计时。");
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn time_entry_is_unambiguous() {
        assert_eq!(parse("00:00"), NaiveTime::from_hms_opt(0, 0, 0));
        assert_eq!(parse("23:59:59"), NaiveTime::from_hms_opt(23, 59, 59));
        for text in [
            "24:00", "23:00:60", "12:5", "1:00:00", "10:60", "01.02", "+1:02", "10:10:", "今天",
        ] {
            assert!(parse(text).is_none());
        }
    }
    #[test]
    fn midnight_and_dst_are_resolved_before_approval() {
        let zone = FixedOffset::east_opt(8 * 3600).unwrap();
        let target = zone.with_ymd_and_hms(2027, 1, 1, 0, 0, 4).single().unwrap();
        let now = target.timestamp_millis() - 5000;
        let trigger = resolve(LocalResult::Single(target), now).unwrap();
        assert_eq!(label(trigger), "2027-01-01 · 指定时刻 00:00:04 UTC+08:00");
        assert_eq!(trigger.target_ms(), Some(target.timestamp_millis() as u64));
        assert!(resolve(LocalResult::Single(target), now + 5001).is_err());
        assert!(resolve(LocalResult::Single(target), now - 86400000).is_err());
        assert!(resolve::<FixedOffset>(LocalResult::None, now).is_err());
        assert!(
            resolve(
                LocalResult::Ambiguous(target, target + Duration::hours(1)),
                now
            )
            .is_err()
        );
    }
}
