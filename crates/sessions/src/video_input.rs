//! One last observation per layer and take, including series older than the
//! recent-events list. The aggregate must never sum cumulative minute samples.
use orange_program::scene::capture::health::{Change, Event};
use std::collections::BTreeSet;

#[derive(Default)]
pub struct CaptureSummary {
    pub series: u64,
    pub interruptions: u64,
    pub recoveries: u64,
    pub longest_loss_ms: u64,
    pub unfinished: u64,
    pub unreadable: u64,
    pub latest: Vec<Event>,
}

impl CaptureSummary {
    pub(super) fn read(tx: &rusqlite::Transaction<'_>, session: &str) -> rusqlite::Result<Self> {
        let mut summary = Self::default();
        let mut seen = BTreeSet::new();
        let mut query=tx.prepare("SELECT detail FROM broadcast_events WHERE session=?1 AND kind='video_input' ORDER BY seq DESC")?;
        let mut rows = query.query([session])?;
        while let Some(row) = rows.next()? {
            let Ok(value) = serde_json::from_str::<Event>(row.get_ref(0)?.as_str()?) else {
                summary.unreadable += 1;
                continue;
            };
            let r = value.reading;
            if !seen.insert((value.start_48k, r.scene, r.layer)) {
                continue;
            }
            summary.series += 1;
            summary.unfinished += u64::from(value.change != Change::End);
            summary.interruptions = summary.interruptions.saturating_add(r.interruptions);
            summary.recoveries = summary.recoveries.saturating_add(r.recoveries);
            summary.longest_loss_ms = summary.longest_loss_ms.max(r.longest_loss_ms);
            if summary.latest.len() < 200 {
                summary.latest.push(value);
            }
        }
        Ok(summary)
    }
}

#[test]
fn summaries_cover_old_takes_without_counting_minute_updates_twice() {
    use serde_json::json;
    let mut db = rusqlite::Connection::open_in_memory().unwrap();
    let tx = db.transaction().unwrap();
    tx.execute_batch(
        "CREATE TABLE broadcast_events(seq INTEGER PRIMARY KEY,session TEXT,kind TEXT,detail TEXT)",
    )
    .unwrap();
    let push = |session: &str, start: u64, change: &str, gaps: u64| {
        let body = json!({"start_48k":start,"sample_48k":start+1920,"change":change,"suppressed":0,"reading":{
            "scene":5,"layer":3,"kind":"display","elapsed_ms":40,"available":true,"first_frame_ms":0,
            "width":80,"height":45,"polls":10,"available_polls":7,"updates":3,"updates_per_second_x10":null,
            "last_update_ms":0,"longest_poll_ms":20,"interruptions":gaps,"recoveries":gaps,"current_loss_ms":0,
            "longest_loss_ms":gaps*10,"resizes":0,"producer_changes":0
        }});
        tx.execute(
            "INSERT INTO broadcast_events(session,kind,detail) VALUES(?1,'video_input',?2)",
            [session, &body.to_string()],
        )
        .unwrap();
    };
    for i in 0..201 {
        push("show", i * 48000, "minute", 1);
        push("show", i * 48000, "end", if i == 0 { 3 } else { 2 });
    }
    push("show", 202 * 48000, "start", 0);
    push("other", 0, "end", 99);
    tx.execute(
        "INSERT INTO broadcast_events(session,kind,detail) VALUES('show','video_input','broken')",
        [],
    )
    .unwrap();
    let report = CaptureSummary::read(&tx, "show").unwrap();
    assert_eq!(report.latest.len(), 200);
    assert_eq!(report.series, 202);
    assert_eq!((report.interruptions, report.recoveries), (403, 403));
    assert_eq!(report.longest_loss_ms, 30);
    assert_eq!((report.unfinished, report.unreadable), (1, 1));
    assert_eq!(report.latest[0].start_48k, 202 * 48000);
}
