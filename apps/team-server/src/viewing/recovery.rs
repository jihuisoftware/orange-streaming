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
            if let Some(expected) = expected(row.get(3), row.get(4), control) {
                result.insert(
                    row.get(0),
                    Offer {
                        loopback: row.get(1),
                        connection: row.get(2),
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
