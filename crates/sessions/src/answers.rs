//! A per-session question log keyed by local generation. Neither provider
//! identifiers, chat text, answer drafts nor model prompts are stored here.
pub mod replay;
use rusqlite::{Transaction, params};
use serde_json::Value;
use std::{collections::HashMap, io::Write};

pub(super) const SCHEMA: &str = "
    CREATE TABLE IF NOT EXISTS studio_answers(
        session TEXT NOT NULL, generation INTEGER NOT NULL, number INTEGER NOT NULL,
        destination TEXT NOT NULL, connection INTEGER NOT NULL, state TEXT NOT NULL,
        selected INTEGER NOT NULL, approved INTEGER, last_update INTEGER NOT NULL,
        PRIMARY KEY(session,generation), UNIQUE(session,number),
        FOREIGN KEY(session,destination) REFERENCES broadcast_targets(session,id)
    );
    CREATE TABLE IF NOT EXISTS answer_sources(
        session TEXT NOT NULL,generation INTEGER NOT NULL,slots TEXT NOT NULL,
        PRIMARY KEY(session,generation),
        FOREIGN KEY(session,generation) REFERENCES studio_answers(session,generation)
    );
    CREATE TABLE IF NOT EXISTS manual_answers(
        session TEXT NOT NULL,generation INTEGER NOT NULL,
        PRIMARY KEY(session,generation),
        FOREIGN KEY(session,generation) REFERENCES studio_answers(session,generation)
    );
    CREATE TABLE IF NOT EXISTS answer_recoveries(
        session TEXT NOT NULL,generation INTEGER NOT NULL,
        reason TEXT NOT NULL CHECK(reason IN ('operator','model_error')),
        PRIMARY KEY(session,generation),
        FOREIGN KEY(session,generation) REFERENCES studio_answers(session,generation)
    );";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DraftRecovery {
    Operator,
    ModelError,
}

impl DraftRecovery {
    fn parse(reason: &str) -> Option<Self> {
        match reason {
            "operator" => Some(Self::Operator),
            "model_error" => Some(Self::ModelError),
            _ => None,
        }
    }

    fn reason(self) -> &'static str {
        match self {
            Self::Operator => "operator",
            Self::ModelError => "model_error",
        }
    }
}

pub(super) struct Update {
    generation: i64,
    state: &'static str,
    origin: Option<(i64, String, i64)>,
    manual: bool,
    recovery: Option<DraftRecovery>,
    slots: Vec<u8>,
    programme: Option<replay::Programme>,
}
fn slots(value: &Value) -> Vec<u8> {
    serde_json::from_value::<Vec<u8>>(value.clone())
        .ok()
        .filter(|v| orange_program::materials::Picks::valid_slots(v))
        .unwrap_or_default()
}
impl Update {
    pub(super) fn read(cue: &Value) -> Option<Self> {
        let state = [
            "thinking",
            "awaiting_review",
            "approved",
            "synthesizing",
            "speaking",
            "finished",
            "rejected",
            "failed",
            "expired",
            "cancelled",
        ]
        .into_iter()
        .find(|s| cue["state"] == *s)?;
        let generation = cue["generation"].as_i64().filter(|n| *n > 0)?;
        let tag = &cue["comment"];
        let manual = cue["manual"] == true && state == "awaiting_review";
        let origin = if state == "thinking" || manual {
            let n = tag["number"].as_i64().filter(|n| *n > 0)?;
            let target = tag["target"].as_u64().filter(|n| (1..=16).contains(n))?;
            let connection = tag["connection"].as_i64().filter(|n| *n > 0)?;
            let prefix = match tag.get("room_output") {
                None | Some(Value::Bool(false)) => "target",
                Some(Value::Bool(true)) => "output",
                _ => return None,
            };
            Some((n, format!("{prefix}-{target}"), connection))
        } else {
            None
        };
        let programme = match (
            state,
            cue["start_sample_48k"].as_i64(),
            cue["samples"].as_i64(),
        ) {
            ("finished", Some(start), Some(samples)) => replay::Programme::new(start, samples),
            _ => None,
        };
        Some(Self {
            slots: slots(&cue["picked_slots"]),
            manual,
            recovery: cue["draft_recovery"]
                .as_str()
                .and_then(DraftRecovery::parse),
            programme,
            generation,
            state,
            origin,
        })
    }
    pub(super) fn save(self, tx: &Transaction<'_>, session: &str, at: i64) -> rusqlite::Result<()> {
        if let Some((number, destination, connection)) = self.origin {
            let changed=tx.execute("INSERT INTO studio_answers(session,generation,number,destination,connection,state,selected,last_update)
                SELECT ?1,?2,?3,id,?5,?7,?6,?6 FROM broadcast_platforms
                WHERE session=?1 AND id=?4 AND platform IN ('youtube','twitch') ON CONFLICT DO NOTHING",
                params![session,self.generation,number,destination,connection,at,self.state])?;
            if changed == 1 && !self.slots.is_empty() {
                tx.execute(
                    "INSERT INTO answer_sources(session,generation,slots) VALUES(?1,?2,?3)",
                    params![
                        session,
                        self.generation,
                        serde_json::json!(self.slots).to_string()
                    ],
                )?;
            }
            if changed == 1 && self.manual {
                tx.execute(
                    "INSERT INTO manual_answers(session,generation) VALUES(?1,?2)",
                    params![session, self.generation],
                )?;
            }
        } else {
            // A recovery is a change of drafting method on an existing model
            // selection. Late events cannot reclassify an approved/closed turn.
            if self.state == "awaiting_review"
                && let Some(reason) = self.recovery
            {
                let changed = tx.execute(
                    "UPDATE studio_answers SET state='awaiting_review',last_update=?3
                     WHERE session=?1 AND generation=?2 AND state='thinking' AND approved IS NULL",
                    params![session, self.generation, at],
                )?;
                if changed == 1 {
                    tx.execute(
                        "INSERT INTO answer_recoveries(session,generation,reason) VALUES(?1,?2,?3)",
                        params![session, self.generation, reason.reason()],
                    )?;
                }
                return Ok(());
            }
            let changed=tx.execute("UPDATE studio_answers SET state=?3,last_update=?4,approved=CASE WHEN ?3='approved' THEN COALESCE(approved,?4) ELSE approved END
                WHERE session=?1 AND generation=?2 AND state NOT IN ('finished','rejected','expired','failed','cancelled')",
                params![session,self.generation,self.state,at])?;
            if changed == 1
                && let Some(t) = self.programme
            {
                tx.execute("INSERT INTO answer_programme(session,generation,start_sample,samples) VALUES(?1,?2,?3,?4)",
                    params![session,self.generation,t.start_sample_48k,t.samples])?;
            }
        }
        Ok(())
    }
}
pub struct Answer {
    /// Positions in the session's immutable, published notebook.
    pub picked_slots: Vec<u8>,
    /// The original selection used the manual path without calling a model.
    pub manual: bool,
    pub recovery: Option<DraftRecovery>,
    pub number: i64,
    pub destination: String,
    pub connection: i64,
    pub generation: i64,
    pub state: String,
    pub selected_ms: i64,
    pub approved_ms: Option<i64>,
    pub updated_ms: i64,
    pub programme: Option<replay::Programme>,
    pub loopback: Option<bool>,
    pub platform_replay: Option<replay::Receipt>,
    pub controlled_replay: Option<replay::Receipt>,
}
fn each(
    tx: &Transaction<'_>,
    session: &str,
    page: Option<u64>,
    mut visit: impl FnMut(Answer) -> super::Result<()>,
) -> super::Result<()> {
    let mut query = tx.prepare(
        "SELECT a.number,a.destination,a.connection,a.generation,a.state,a.selected,a.approved,a.last_update,
            t.start_sample,t.samples,p.loopback,m.generation IS NOT NULL,b.slots,recovery.reason
        FROM studio_answers a LEFT JOIN answer_programme t ON t.session=a.session AND t.generation=a.generation
        LEFT JOIN progress_sources p ON p.session=a.session AND p.id=a.destination
        LEFT JOIN manual_answers m ON m.session=a.session AND m.generation=a.generation
        LEFT JOIN answer_recoveries recovery ON recovery.session=a.session AND recovery.generation=a.generation
        LEFT JOIN answer_sources b ON b.session=a.session AND b.generation=a.generation
        WHERE a.session=?1 ORDER BY a.number DESC LIMIT ?2 OFFSET ?3",
    )?;
    let limit = if page.is_some() { PAGE_SIZE as i64 } else { -1 };
    let offset = page
        .unwrap_or(0)
        .checked_mul(PAGE_SIZE)
        .ok_or("Invalid answer page")?;
    let mut rows = query.query(params![session, limit, offset])?;
    while let Some(r) = rows.next()? {
        let generation = r.get(3)?;
        let receipt = |platform| {
            if page.is_some() {
                replay::latest(tx, session, generation, platform)
            } else {
                Ok(None)
            }
        };
        visit(Answer {
            programme: match (r.get::<_, Option<i64>>(8)?, r.get::<_, Option<i64>>(9)?) {
                (Some(a), Some(b)) => replay::Programme::new(a, b),
                _ => None,
            },
            loopback: r.get(10)?,
            manual: r.get(11)?,
            recovery: r
                .get::<_, Option<String>>(13)?
                .as_deref()
                .and_then(DraftRecovery::parse),
            picked_slots: r
                .get::<_, Option<String>>(12)?
                .and_then(|data| serde_json::from_str(&data).ok())
                .as_ref()
                .map(slots)
                .unwrap_or_default(),
            platform_replay: receipt(true)?,
            controlled_replay: receipt(false)?,
            number: r.get(0)?,
            destination: r.get(1)?,
            connection: r.get(2)?,
            generation,
            state: r.get(4)?,
            selected_ms: r.get(5)?,
            approved_ms: r.get(6)?,
            updated_ms: r.get(7)?,
        })?;
    }
    Ok(())
}
pub const PAGE_SIZE: u64 = 200;

pub(super) fn recent(tx: &Transaction<'_>, session: &str, page: u64) -> super::Result<Vec<Answer>> {
    let mut rows = vec![];
    each(tx, session, Some(page), |r| {
        rows.push(r);
        Ok(())
    })?;
    Ok(rows)
}
pub(super) fn export(
    tx: &Transaction<'_>,
    id: &str,
    aliases: &HashMap<String, String>,
    out: &mut impl Write,
) -> super::Result<()> {
    each(tx, id, None, |r| {
        writeln!(
            out,
            "{}",
            serde_json::json!({"type":"studio_answer","number":r.number,"method":match r.recovery {
                Some(DraftRecovery::Operator) => "model_to_operator",
                Some(DraftRecovery::ModelError) => "model_error_to_operator",
                None if r.manual => "operator",
                None => "model",
            },
            "destination":aliases.get(&r.destination),"connection":r.connection,"generation":r.generation,"state":r.state,
            "programme":r.programme,"selected_ms":r.selected_ms,"approved_ms":r.approved_ms,"last_update_ms":r.updated_ms})
        )?;
        Ok(())
    })
}
