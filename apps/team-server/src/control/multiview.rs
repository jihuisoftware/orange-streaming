//! One roster snapshot per page. All schedule rows are locked in the same
//! order before reading preview demand, so a takeover cannot mix generations.
use super::{Api, BAD, DB, Transaction, media_fade};
use axum::http::StatusCode;
use orange_program::{
    canvas::Canvas,
    team::{Member, Role, SceneControl, multiview::*},
};

pub(crate) async fn read(
    tx: &Transaction<'_>,
    team: i64,
    user: &Member,
    after: i64,
    cursors: &[Cursor],
) -> Api<Page> {
    if !valid_request(after, cursors) {
        return Err(BAD);
    }
    // The caller never supplies a tenant or a list of schedules to fetch.
    // Cursor identifiers can only suppress a resend for an already chosen row.
    let rows=tx.query(
        "SELECT s.id,s.room,s.attempts,s.draft->>'title',s.state,
            to_char(to_timestamp(s.ends) AT TIME ZONE 'UTC','YYYY-MM-DD HH24:MI:SS'),
            coalesce(os_publisher_live(s.heartbeat,s.granted_at) AND s.heartbeat>=extract(epoch FROM clock_timestamp())-6,false),
            r.canvases::text,s.scene_digest IS NOT NULL,
            (c.value->'scene_control')::text,
            coalesce(c.value->'media_return_version'='1'::jsonb,false),
            EXISTS(SELECT 1 FROM os_live_cues q WHERE q.schedule=s.id AND q.generation=s.attempts
                AND q.kind='scene_switch' AND q.state IN ('queued','claimed')),
            d.total,d.sending,d.retrying,
            (SELECT count(*)::integer FROM os_alerts a WHERE a.team=s.team AND a.schedule=s.id
                AND a.generation=s.attempts AND a.closed IS NULL AND a.kind='no_audio'),
            (SELECT count(*)::integer FROM os_alerts a WHERE a.team=s.team AND a.schedule=s.id
                AND a.generation=s.attempts AND a.closed IS NULL AND a.kind='no_video')
        FROM os_schedules s
        JOIN os_routes r ON r.id=s.route AND r.team=s.team AND r.room=s.room
        LEFT JOIN os_control_status c ON c.schedule=s.id AND c.generation=s.attempts
        CROSS JOIN LATERAL (
            SELECT count(*)::integer AS total,
                count(*) FILTER(WHERE x->>'state'='sending')::integer AS sending,
                count(*) FILTER(WHERE x->>'state'='retrying')::integer AS retrying
            FROM jsonb_array_elements(CASE WHEN jsonb_typeof(c.value->'delivery')='array'
                THEN c.value->'delivery' ELSE '[]'::jsonb END) x
        ) d
        WHERE s.team=$1 AND s.id>$2 AND s.attempts>0 AND s.ends>extract(epoch FROM clock_timestamp())
            AND s.state IN ('starting','sending','stopping','queued')
        ORDER BY s.id LIMIT $3 FOR SHARE OF s",
        &[&team,&after,&(PAGE as i64+1)]).await.map_err(|_|DB)?;
    let mut page = Page {
        team,
        member: user.id,
        role: user.role,
        after,
        more: rows.len() > PAGE,
        items: vec![],
    };
    for row in rows.into_iter().take(PAGE) {
        let show = row.get(0);
        let generation = row.get(2);
        let state = match row.get::<_, &str>(4) {
            "queued" => State::Waiting,
            "stopping" => State::Stopping,
            _ if !row.get::<_, bool>(6) => State::Unreachable,
            "sending" => State::Live,
            _ => State::Starting,
        };
        let mut item = Item {
            show,
            room: row.get(1),
            generation,
            title: row.get::<_, Option<String>>(3).unwrap_or_default(),
            state,
            ends_utc: row.get(5),
            picture: None,
            destinations: 0,
            sending: 0,
            retrying: 0,
            audio_alerts: 0,
            video_alerts: 0,
            previews: vec![],
            controls: None,
        };
        if state == State::Live {
            let mut minimum = 0;
            item.destinations = row.get::<_, i32>(12) as u32;
            item.sending = row.get::<_, i32>(13) as u32;
            item.retrying = row.get::<_, i32>(14) as u32;
            item.audio_alerts = row.get::<_, i32>(15) as u32;
            item.video_alerts = row.get::<_, i32>(16) as u32;
            if row.get::<_, bool>(8) {
                let scene = row
                    .get::<_, Option<&str>>(9)
                    .and_then(|s| serde_json::from_str::<SceneControl>(s).ok());
                if let Some(scene) = scene
                    && let Some(at) = scene.sample_48k
                    && !scene.pending
                    && !row.get::<_, bool>(11)
                {
                    minimum = at;
                    item.picture = Some(if !scene.backup {
                        Picture::Primary
                    } else if scene.custom_backup {
                        Picture::Backup
                    } else {
                        Picture::Slate
                    });
                    if user.role != Role::Viewer {
                        let media_return = scene.backup && row.get::<_, bool>(10);
                        let media_fade = if media_return {
                            media_fade::read(tx, team, show, generation).await?
                        } else {
                            None
                        };
                        item.controls = Some(Controls {
                            scene,
                            media_return,
                            media_fade,
                        });
                    }
                } else {
                    item.picture = Some(Picture::Changing);
                }
            }
            let canvases: Vec<Canvas> = serde_json::from_str(row.get(7)).map_err(|_| DB)?;
            for canvas in [Canvas::Landscape, Canvas::Portrait] {
                if !canvases.contains(&canvas) {
                    continue;
                }
                let after = cursors
                    .iter()
                    .find(|c| (c.show, c.generation, c.canvas) == (show, generation, canvas))
                    .map(|c| c.sample_48k);
                match crate::preview::read(tx, team, show, generation, canvas, after).await {
                    Ok(mut p) => {
                        // Keep demand alive on cover while suppressing every
                        // picture from before the acknowledged scene boundary.
                        if item.picture == Some(Picture::Changing) {
                            continue;
                        }
                        if p.sample_48k.is_some_and(|s| s < 0 || (s as u64) < minimum) {
                            p.jpeg = None;
                            p.age_ms = None;
                            p.sample_48k = None;
                        }
                        item.previews.push(p);
                    }
                    Err(StatusCode::CONFLICT) => {
                        item.previews.clear();
                        item.controls = None;
                        item.picture = None;
                        item.state = State::Unreachable;
                        item.destinations = 0;
                        item.sending = 0;
                        item.retrying = 0;
                        item.audio_alerts = 0;
                        item.video_alerts = 0;
                        break;
                    }
                    Err(e) => return Err(e),
                }
            }
        }
        page.items.push(item);
    }
    Ok(page)
}
