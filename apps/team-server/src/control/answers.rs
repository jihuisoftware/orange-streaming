//! Numeric history outlives the transient moderation queue. Never read
//! command payloads, provider keys or question text into an archive page.
use super::{Api, BAD, DB, StatusCode, Transaction, Value};
use orange_program::team::answers::{Dispatch, Entry, Method, PAGE, Page, Report, Stage, WINDOW};
use tokio_postgres::Error;

pub(crate) async fn withdrawn(
    tx: &Transaction<'_>,
    show: i64,
    generation: i32,
    turn: u64,
) -> Result<bool, Error> {
    let Ok(turn) = i64::try_from(turn) else {
        return Ok(true);
    };
    Ok(tx
        .query_opt(
            "SELECT 1 FROM os_live_cues WHERE schedule=$1 AND generation=$2
        AND kind='ask' AND answer_withdrawn AND answer_progress IS NOT NULL
        AND (answer_progress->>'turn')::bigint=$3 LIMIT 1",
            &[&show, &generation, &turn],
        )
        .await?
        .is_some())
}

pub(crate) async fn disconnect(tx: &Transaction<'_>, show: i64) -> Result<(), Error> {
    tx.execute("UPDATE os_live_cues SET answer_withdrawn=true
        WHERE schedule=$1 AND id IN(SELECT cue FROM os_chat_messages WHERE schedule=$1 AND cue IS NOT NULL)",
        &[&show]).await?;
    Ok(())
}

async fn finish(
    tx: &Transaction<'_>,
    show: i64,
    generation: i32,
    receipt: i64,
) -> Result<(), Error> {
    tx.execute("WITH done AS (UPDATE os_live_cues SET reply_finished=true
       WHERE id=$1 AND schedule=$2 AND generation=$3 AND kind='comment_reply'
         AND NOT reply_finished AND state IN ('claimed','accepted','unconfirmed') RETURNING creator)
       INSERT INTO os_events(team,member,action,subject,detail)
       SELECT s.team,d.creator,'reply_finished',s.id,$1::bigint::text FROM os_schedules s CROSS JOIN done d WHERE s.id=$2",
       &[&receipt,&show,&generation]).await?;
    Ok(())
}

pub(crate) async fn observe(
    tx: &Transaction<'_>,
    show: i64,
    generation: i32,
    status: &Value,
) -> Result<(), Error> {
    let Some(window) = status.get("answer_progress").and_then(Value::as_array) else {
        // Version 0.2.142 acknowledged only the current manual line.
        if status["state"] == "finished"
            && let Some(id) = status["team_reply"].as_i64()
        {
            finish(tx, show, generation, id).await?;
        }
        return Ok(());
    };
    if window.is_empty() || window.len() > WINDOW {
        return Ok(());
    }
    let reports: Vec<_> = window
        .iter()
        .filter_map(|v| serde_json::from_value::<Report>(v.clone()).ok())
        .filter(|v| v.valid())
        .collect();
    let ids: Vec<_> = reports.iter().map(|v| v.receipt).collect();
    let stops: Vec<_> = status["answer_silence"]
        .as_array()
        .filter(|s| s.len() <= WINDOW)
        .into_iter()
        .flatten()
        .filter_map(|v| {
            serde_json::from_value::<orange_program::team::answers::Silence>(v.clone()).ok()
        })
        .collect();
    for r in tx
        .query(
            "SELECT id,kind,answer_progress::text,answer_withdrawn,answer_silence IS NULL FROM os_live_cues
         WHERE schedule=$1 AND generation=$2 AND id=ANY($3::bigint[])
         AND (answer_number IS NOT NULL OR kind='comment_reply')
         AND state IN ('claimed','accepted','unconfirmed')",
            &[&show, &generation, &ids],
        )
        .await?
    {
        let id: i64 = r.get(0);
        let mut matches = reports.iter().filter(|v| v.receipt == id);
        let Some(&next) = matches.next() else {
            continue;
        };
        let manual = r.get::<_, &str>(1) == "comment_reply";
        if matches.next().is_some()
            || reports.iter().filter(|v| v.turn == next.turn).count() != 1
            || manual && (next.stage < Stage::Synthesizing || next.stage == Stage::Rejected)
        {
            continue;
        }
        let old=r.get::<_,Option<&str>>(2).and_then(|s|serde_json::from_str::<Report>(s).ok());
        if old!=Some(next){
            if old.is_some_and(|prior|!next.follows(prior)){continue;}
            tx.execute(
                "UPDATE os_live_cues SET answer_progress=$2::text::jsonb WHERE id=$1",
                &[&id,&serde_json::json!(next).to_string()],
            ).await?;
            if manual && next.stage==Stage::Finished{
                finish(tx,show,generation,id).await?;
            }
        }
        // The encoder boundary may arrive one heartbeat after cancellation.
        if r.get::<_,bool>(3) && r.get::<_,bool>(4) && next.stage==Stage::Cancelled {
            let mut matches=stops.iter().filter(|stop|stop.receipt==id);
            if let Some(stop)=matches.next() && matches.next().is_none() && stop.confirms(next){
                tx.execute("UPDATE os_live_cues SET answer_silence=$2::text::jsonb
                    WHERE id=$1 AND answer_silence IS NULL AND answer_withdrawn",
                    &[&id,&serde_json::json!(stop).to_string()]).await?;
            }
        }
    }
    Ok(())
}

pub(crate) async fn page(
    tx: &Transaction<'_>,
    team: i64,
    show: i64,
    generation: i32,
    before: Option<i64>,
) -> Api<Page> {
    if generation <= 0 || before.is_some_and(|v| v <= 0) {
        return Err(BAD);
    }
    tx.query_opt(
        "SELECT 1 FROM os_playout_runs r JOIN os_schedules s ON s.id=r.schedule
      WHERE s.team=$1 AND r.schedule=$2 AND r.generation=$3",
        &[&team, &show, &generation],
    )
    .await
    .map_err(|_| DB)?
    .ok_or(StatusCode::NOT_FOUND)?;
    let rows=tx.query("SELECT q.id,q.answer_number,
        floor(extract(epoch FROM q.answer_selected_at)*1000)::bigint,
        q.kind,q.creator,q.reply_author,q.reply_draft,q.answer_withdrawn,q.state,
        q.answer_progress::text,q.reply_finished,v.creator,v.review_approved,q.answer_silence::text
      FROM os_live_cues q JOIN os_schedules s ON s.id=q.schedule
      LEFT JOIN LATERAL (
        SELECT r.creator,r.review_approved FROM os_live_cues r
        WHERE q.kind='ask' AND r.schedule=q.schedule AND r.generation=q.generation
          AND r.review_turn=(q.answer_progress->>'turn')::bigint AND r.state='accepted' AND r.kind='review'
        ORDER BY r.id LIMIT 1
      ) v ON true
      WHERE s.team=$1 AND q.schedule=$2 AND q.generation=$3 AND ($4::bigint IS NULL OR q.id<$4)
        AND (q.answer_number IS NOT NULL OR q.kind='comment_reply')
      ORDER BY q.id DESC LIMIT $5",&[&team,&show,&generation,&before,&((PAGE+1) as i64)]).await.map_err(|_|DB)?;
    let mut page = Page {
        show,
        generation,
        before,
        more: rows.len() > PAGE,
        entries: Vec::new(),
    };
    for r in rows.into_iter().take(PAGE) {
        let manual = r.get::<_, &str>(3) == "comment_reply";
        let progress = r
            .get::<_, Option<&str>>(9)
            .map(serde_json::from_str::<Report>)
            .transpose()
            .map_err(|_| DB)?;
        let creator = r.get(4);
        let dispatch = serde_json::from_value::<Dispatch>(Value::from(r.get::<_, &str>(8)))
            .unwrap_or(Dispatch::Unconfirmed);
        page.entries.push(Entry {
            silence: r
                .get::<_, Option<&str>>(13)
                .map(serde_json::from_str)
                .transpose()
                .map_err(|_| DB)?,
            receipt: r.get(0),
            comment: r.get(1),
            selected_ms: r.get(2),
            selector: r.get::<_, Option<i64>>(5).unwrap_or(creator),
            method: if manual {
                Method::Operator
            } else {
                Method::Model
            },
            draft: r.get(6),
            reviewer: if manual { Some(creator) } else { r.get(11) },
            approved: if manual { Some(true) } else { r.get(12) },
            withdrawn: r.get(7),
            dispatch,
            progress,
            finished: progress.map_or_else(|| r.get(10), |p| p.stage == Stage::Finished),
        });
    }
    if !page.valid() {
        return Err(DB);
    }
    Ok(page)
}
