//! Resolve segment labels from the immutable booking. Only cursor data
//! comes from the worker, so a later edit cannot retarget an instruction.
use super::{Api, DB, Transaction};
use orange_program::{
    rundown::Kind,
    team::{
        Draft,
        programme::{Entry, Programme, Progress},
    },
};

fn assemble(
    progress: Progress,
    generation: i32,
    draft: Draft,
    fresh: bool,
    pending: bool,
) -> Option<Programme> {
    if !progress.valid()
        || !draft
            .rundown
            .scripted(if generation == 1 { &draft.opening } else { "" })
        || draft.rundown.looping != progress.looping
    {
        return None;
    }
    let mut segments = Vec::new();
    // The original opening is an extra non-repeating segment. A successor
    // never receives that opening, even after explicit operator intervention.
    if generation == 1 && !draft.opening.trim().is_empty() {
        segments.push(Entry {
            title: "房间开场词".into(),
            kind: Kind::Opening,
        });
    }
    segments.extend(draft.rundown.items.into_iter().map(|s| Entry {
        title: s.title,
        kind: s.kind,
    }));
    (progress.count == segments.len()).then_some(Programme {
        progress,
        segments,
        fresh,
        pending,
    })
}

pub(super) async fn read(
    tx: &Transaction<'_>,
    team: i64,
    id: i64,
    generation: i32,
) -> Api<Option<Programme>> {
    let Some(row)=tx.query_opt(
        "SELECT s.draft::text,(c.value->'programme')::text,
           coalesce(c.received_at BETWEEN clock_timestamp()-interval '3 seconds' AND clock_timestamp()
                    AND os_publisher_live(s.heartbeat,s.granted_at)
                    AND s.ends>extract(epoch FROM clock_timestamp()),false),
           EXISTS(SELECT 1 FROM os_live_cues q WHERE q.schedule=s.id AND q.generation=c.generation
                  AND q.kind='programme' AND q.state IN ('queued','claimed'))
         FROM os_schedules s JOIN os_control_status c ON c.schedule=s.id AND c.generation=s.attempts
         WHERE s.team=$1 AND s.id=$2 AND s.attempts=$3 AND s.state='sending'",
         &[&team,&id,&generation]).await.map_err(|_|DB)? else{return Ok(None)};
    let Some(progress) = row
        .get::<_, Option<&str>>(1)
        .and_then(|raw| serde_json::from_str(raw).ok())
    else {
        return Ok(None);
    };
    let draft = serde_json::from_str(row.get(0)).map_err(|_| DB)?;
    Ok(assemble(
        progress,
        generation,
        draft,
        row.get(2),
        row.get(3),
    ))
}

#[test]
fn replacement_titles_omit_the_opening_and_never_include_script_bodies() {
    use orange_program::team::programme::State;
    let draft = || {
        serde_json::from_value(serde_json::json!({
            "title":"booked","opening":"private opening","rundown":{"items":[
                {"title":"Frozen","kind":"product","text":"private script"}
            ]}
        }))
        .unwrap()
    };
    let mut p = Progress {
        count: 2,
        index: Some(0),
        state: State::Playing,
        revision: 2,
        cycle: 1,
        looping: false,
        position_ms: 100,
        total_ms: None,
        inserting: false,
    };
    let first = assemble(p, 1, draft(), true, false).unwrap();
    assert_eq!(first.segments[0].kind, Kind::Opening);
    assert_eq!(first.segments[1].title, "Frozen");
    assert!(!serde_json::to_string(&first).unwrap().contains("private"));
    assert!(assemble(p, 2, draft(), true, false).is_none());
    p.count = 1;
    let replacement = assemble(p, 2, draft(), true, false).unwrap();
    assert_eq!(replacement.segments[0].kind, Kind::Product);
    assert!(
        !serde_json::to_string(&replacement)
            .unwrap()
            .contains("private")
    );
}
