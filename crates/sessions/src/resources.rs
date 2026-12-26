//! One bounded numeric summary per worker minute. Repeated writes replace
//! the partial minute, without pushing operator events out of the history.
use super::Result;
use orange_program::resources::Minute;
use rusqlite::{Transaction, params};
use std::io::Write;

pub(super) const SCHEMA: &str = "
CREATE TABLE IF NOT EXISTS process_minutes(
 session TEXT NOT NULL REFERENCES broadcasts(id),minute INTEGER NOT NULL,
 elapsed_ms INTEGER NOT NULL,stats TEXT NOT NULL,PRIMARY KEY(session,minute));";

pub(super) fn save(tx: &Transaction<'_>, id: &str, reading: Minute) -> Result<()> {
    tx.execute("INSERT INTO process_minutes VALUES(?1,?2,?3,?4)
        ON CONFLICT(session,minute) DO UPDATE SET elapsed_ms=excluded.elapsed_ms,stats=excluded.stats
        WHERE excluded.elapsed_ms>process_minutes.elapsed_ms",
        params![id,reading.minute,reading.elapsed_ms,serde_json::to_string(&reading)?])?;
    Ok(())
}

fn each(
    tx: &Transaction<'_>,
    id: &str,
    suffix: &str,
    mut visit: impl FnMut(Option<Minute>) -> Result<()>,
) -> Result<()> {
    let mut stmt = tx.prepare(&format!(
        "SELECT minute,stats FROM process_minutes WHERE session=?1 {suffix}"
    ))?;
    let mut rows = stmt.query([id])?;
    while let Some(row) = rows.next()? {
        // A corrupt optional counter must not hide recordings or inject
        // arbitrary database text into a support export.
        let minute = row.get::<_, u64>(0).ok();
        let value = row
            .get_ref(1)?
            .as_str()
            .ok()
            .and_then(|s| serde_json::from_str::<Minute>(s).ok())
            .filter(|m| m.valid() && Some(m.minute) == minute);
        visit(value)?;
    }
    Ok(())
}

pub(super) fn recent(tx: &Transaction<'_>, id: &str) -> Result<(Vec<Minute>, u64)> {
    let mut result = Vec::new();
    let mut unreadable = 0;
    each(tx, id, "ORDER BY minute DESC LIMIT 1440", |m| {
        if let Some(m) = m {
            result.push(m);
        } else {
            unreadable += 1;
        }
        Ok(())
    })?;
    result.reverse();
    Ok((result, unreadable))
}

pub(super) fn export(tx: &Transaction<'_>, id: &str, out: &mut impl Write) -> Result<()> {
    each(tx, id, "ORDER BY minute", |m| {
        writeln!(
            out,
            "{}",
            serde_json::json!({"type":"process_minute","stats":m,"unreadable":m.is_none()})
        )?;
        Ok(())
    })
}

#[cfg(test)]
#[test]
fn the_desktop_bounds_its_window_while_the_export_keeps_all_minutes() {
    let mut conn = rusqlite::Connection::open_in_memory().unwrap();
    conn.execute_batch(
        "CREATE TABLE broadcasts(id TEXT PRIMARY KEY);INSERT INTO broadcasts VALUES('a')",
    )
    .unwrap();
    conn.execute_batch(SCHEMA).unwrap();
    let tx = conn.transaction().unwrap();
    for minute in 0..1442 {
        save(
            &tx,
            "a",
            Minute {
                minute,
                elapsed_ms: minute * 60_000 + 1,
                observed_at_ms: 1,
                missing: 1,
                ..Default::default()
            },
        )
        .unwrap();
    }
    let (rows, bad) = recent(&tx, "a").unwrap();
    assert_eq!(
        (rows.len(), rows[0].minute, rows[1439].minute, bad),
        (1440, 2, 1441, 0)
    );
    let mut data = Vec::new();
    export(&tx, "a", &mut data).unwrap();
    assert_eq!(data.iter().filter(|&&b| b == b'\n').count(), 1442);
}
