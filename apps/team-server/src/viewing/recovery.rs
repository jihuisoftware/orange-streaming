//! Recovery after a lease loss, planned transfer or supervisor restart.
use crate::store::Api;
use axum::http::StatusCode;
use orange_program::team::{
    SceneControl,
    recovery::{Offer, Picture, Recognition, Summary},
};
use std::collections::BTreeMap;
use tokio_postgres::Transaction;
const DB: StatusCode = StatusCode::SERVICE_UNAVAILABLE;

fn expected(
    scene: bool,
    output: Option<&str>,
    control: Option<SceneControl>,
) -> Option<Recognition> {
    // A damaged primary can leave only a fixed backup or pause slate.
    // Those workers have no switch control or scene revision.
    let Some(c) = control else {
        let picture = match (scene, output) {
            (false, None) => Picture::Presenter,
            (true, Some("backup")) => Picture::Backup,
            (true, Some("slate")) => Picture::Slate,
            _ => return None,
        };
        return Some(Recognition {
            picture,
            revision: None,
        });
    };
    if !scene || c.pending || c.sample_48k.is_none() {
        return None;
    }
    let picture = match (output?, c.backup, c.custom_backup) {
        ("primary", false, _) => Picture::Primary,
        ("backup", true, true) => Picture::Backup,
        ("slate", true, false) => Picture::Slate,
        _ => return None,
    };
    Some(Recognition {
        picture,
        revision: Some(c.revision),
    })
}

/// Workers mirror the video clock for older services. A missing tracks
/// object is the legacy protocol. Invalid audio must never suppress a
/// valid picture-only confirmation or appear to be a legacy report.
fn progress(lane: &serde_json::Value, delay: u64) -> Option<(i64, Option<bool>)> {
    let fresh = |age: u64| age.saturating_add(delay) <= orange_program::viewing::SEND_PROGRESS_MS;
    let connection = lane["connection"].as_i64().filter(|n| *n > 0)?;
    let video = lane["video_age_ms"].as_u64().filter(|age| fresh(*age))?;
    let Some(tracks) = lane.get("tracks") else {
        return Some((connection, None));
    };
    let elapsed = tracks["elapsed_ms"].as_u64()?;
    if video > elapsed || tracks["video_age_ms"].as_u64()? != video {
        return None;
    }
    let audio = tracks["audio_age_ms"]
        .as_u64()
        .is_some_and(|age| age <= elapsed && fresh(age));
    Some((connection, Some(audio)))
}

pub(super) async fn offers(
    tx: &Transaction<'_>,
    team: i64,
    show: i64,
    generation: i32,
) -> Api<BTreeMap<String, Offer>> {
    let mut result = BTreeMap::new();
    if generation > 1 {
        let max_age = orange_program::viewing::SEND_PROGRESS_MS as i64;
        for row in tx
            .query(
                include_str!("offers.sql"),
                &[&team, &show, &generation, &max_age],
            )
            .await
            .map_err(|_| DB)?
        {
            let control = match row.get::<_, Option<&str>>(5) {
                None | Some("null") => None,
                Some(raw) => match serde_json::from_str(raw) {
                    Ok(c) => Some(c),
                    Err(_) => continue,
                },
            };
            let Ok(lane) = serde_json::from_str(row.get(2)) else {
                continue;
            };
            let Ok(delay) = u64::try_from(row.get::<_, i64>(6)) else {
                continue;
            };
            if let Some((connection, audio_recent)) = progress(&lane, delay)
                && let Some(expected) = expected(row.get(3), row.get(4), control)
            {
                result.insert(
                    row.get(0),
                    Offer {
                        loopback: row.get(1),
                        connection,
                        audio_recent,
                        expected,
                    },
                );
            }
        }
    }
    Ok(result)
}

pub(crate) async fn summaries(
    tx: &Transaction<'_>,
    team: i64,
    show: i64,
    generation: Option<i32>,
) -> Api<BTreeMap<i32, Summary>> {
    let mut result = BTreeMap::new();
    if generation.is_some_and(|g| g < 2) {
        return Ok(result);
    }
    for row in tx
        .query(include_str!("summaries.sql"), &[&team, &show, &generation])
        .await
        .map_err(|_| DB)?
    {
        let origin =
            serde_json::from_value(serde_json::Value::String(row.get(1))).map_err(|_| DB)?;
        let summary = result.entry(row.get(0)).or_insert_with(|| Summary {
            origin,
            targets: vec![],
        });
        summary
            .targets
            .push(serde_json::from_str(row.get(2)).map_err(|_| DB)?);
    }
    Ok(result)
}

pub(crate) async fn live(
    tx: &Transaction<'_>,
    team: i64,
    show: i64,
    generation: i32,
) -> Api<Option<Summary>> {
    let Some(mut summary) = summaries(tx, team, show, Some(generation))
        .await?
        .remove(&generation)
    else {
        return Ok(None);
    };
    let mut offered = offers(tx, team, show, generation).await?;
    for target in &mut summary.targets {
        target.offer = offered.remove(&target.destination);
    }
    Ok(Some(summary))
}

#[test]
fn recognition_uses_both_clocks_on_one_connection() {
    use serde_json::json;
    let mut lane = json!({"connection":5,"video_age_ms":1});
    assert_eq!(progress(&lane, 2999), Some((5, None)));
    assert_eq!(progress(&lane, 3000), None);
    lane["tracks"] = json!(null);
    assert_eq!(progress(&lane, 0), None);
    lane["tracks"] = json!({"elapsed_ms":100,"video_age_ms":1,"audio_age_ms":100});
    assert_eq!(progress(&lane, 2900), Some((5, Some(true))));
    assert_eq!(progress(&lane, 2901), Some((5, Some(false))));
    for audio in [json!(101), json!(-1), json!(null), json!("5"), json!(1.5)] {
        lane["tracks"]["audio_age_ms"] = audio;
        assert_eq!(progress(&lane, 0), Some((5, Some(false))));
    }
    lane["tracks"]["video_age_ms"] = json!(3);
    assert_eq!(progress(&lane, 0), None);
    lane["tracks"]["video_age_ms"] = json!(1);
    assert_eq!(progress(&lane, u64::MAX), None);
    lane["connection"] = json!("5");
    assert_eq!(progress(&lane, 0), None);
}

#[test]
fn only_committed_pictures_match() {
    let mut c = SceneControl {
        blocked_by: None,
        revision: 5,
        backup: true,
        custom_backup: true,
        pending: true,
        sample_48k: Some(0),
        elapsed_ms: Some(0),
        receipt: None,
    };
    assert_eq!(expected(true, Some("backup"), Some(c)), None);
    c.pending = false;
    assert_eq!(
        expected(true, Some("backup"), Some(c)),
        Some(Recognition {
            picture: Picture::Backup,
            revision: Some(5)
        })
    );
    assert_eq!(expected(true, Some("primary"), Some(c)), None);
    assert_eq!(expected(true, Some("slate"), Some(c)), None);
    c.custom_backup = false;
    assert_eq!(
        expected(true, Some("slate"), Some(c)).unwrap().picture,
        Picture::Slate
    );
    c.backup = false;
    assert_eq!(
        expected(true, Some("primary"), Some(c)).unwrap().picture,
        Picture::Primary
    );
    c.sample_48k = None;
    assert_eq!(expected(true, Some("primary"), Some(c)), None);
    assert_eq!(expected(true, None, None), None);
    assert_eq!(expected(true, Some("primary"), None), None);
    assert_eq!(
        expected(true, Some("backup"), None),
        Some(Recognition {
            picture: Picture::Backup,
            revision: None
        })
    );
    assert_eq!(
        expected(true, Some("slate"), None).unwrap().picture,
        Picture::Slate
    );
    assert_eq!(
        expected(false, None, None).unwrap().picture,
        Picture::Presenter
    );
}
