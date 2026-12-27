//! Reuse the frozen booking snapshot, including cancelled bookings. A
//! missing room or show has the same response as one owned by another team.
use super::{Api, BAD, DB, StatusCode, Transaction};
use orange_program::{
    rundown::reuse::Script,
    team::versions::{Edition, Entry, PAGE, Page},
};

pub(crate) async fn list(
    tx: &Transaction<'_>,
    team: i64,
    room: i64,
    before: Option<i64>,
) -> Api<Page> {
    if before.is_some_and(|n| n <= 0) {
        return Err(BAD);
    }
    tx.query_opt(
        "SELECT 1 FROM os_rooms WHERE team=$1 AND id=$2",
        &[&team, &room],
    )
    .await
    .map_err(|_| DB)?
    .ok_or(StatusCode::NOT_FOUND)?;
    let rows = tx
        .query(
            "SELECT id,revision,starts,draft->>'title',state,
            coalesce(btrim(draft->>'opening'),'') <> '' AS has_opening,
            coalesce(jsonb_array_length(draft->'rundown'->'items'),0) AS segments
         FROM os_schedules
         WHERE team=$1 AND room=$2 AND ($3::bigint IS NULL OR id<$3)
           AND (coalesce(btrim(draft->>'opening'),'') <> ''
             OR coalesce(jsonb_array_length(draft->'rundown'->'items'),0)>0)
         ORDER BY id DESC LIMIT $4",
            &[&team, &room, &before, &(PAGE as i64 + 1)],
        )
        .await
        .map_err(|_| DB)?;
    let more = rows.len() > PAGE;
    let entries = rows
        .into_iter()
        .take(PAGE)
        .map(|r| Entry {
            show: r.get(0),
            revision: r.get(1),
            starts: r.get(2),
            title: r.get(3),
            state: r.get(4),
            opening: r.get(5),
            segments: r.get::<_, i32>(6) as usize,
        })
        .collect();
    Ok(Page {
        room,
        before,
        entries,
        more,
    })
}

pub(crate) async fn get(tx: &Transaction<'_>, team: i64, room: i64, show: i64) -> Api<Edition> {
    // Project the allowed fields in SQL. Never fetch a previous presenter's
    // private instructions, catalogue or voice settings for this operation.
    let row = tx
        .query_opt(
            "SELECT revision, jsonb_build_object(
            'opening', coalesce(draft->>'opening',''),
            'opening_gestures',coalesce(draft->'rundown'->'opening_gestures','[]'::jsonb),
            'items',coalesce(draft->'rundown'->'items','[]'::jsonb))::text
         FROM os_schedules WHERE team=$1 AND room=$2 AND id=$3",
            &[&team, &room, &show],
        )
        .await
        .map_err(|_| DB)?
        .ok_or(StatusCode::NOT_FOUND)?;
    let script: Script = serde_json::from_str(row.get(1)).map_err(|_| BAD)?;
    if !script.valid_source() {
        return Err(BAD);
    }
    Ok(Edition {
        room,
        show,
        revision: row.get(0),
        script,
    })
}
