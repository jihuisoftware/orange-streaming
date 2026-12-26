//! Optional first-generation preference. A show may wait for a matching
//! worker only while it is freshly advertised and fits the frozen show.
//! No claim, output lock or generation is created while yielding.
use super::preflight::{Requirements, candidates};
use orange_program::team::{Draft, ModelDispatch, preflight::ModelState};
use tokio_postgres::{Row, Transaction};

pub(crate) enum Decision {
    Wait,
    Claim(Option<ModelDispatch>),
}

pub(super) fn receipt(value: Option<&str>) -> Option<ModelDispatch> {
    match value? {
        "matched" => Some(ModelDispatch::Matched),
        "fallback" => Some(ModelDispatch::Fallback),
        "timeout" => Some(ModelDispatch::Timeout),
        "recovery" => Some(ModelDispatch::Recovery),
        _ => None,
    }
}
pub(crate) fn code(value: ModelDispatch) -> &'static str {
    match value {
        ModelDispatch::Matched => "matched",
        ModelDispatch::Fallback => "fallback",
        ModelDispatch::Timeout => "timeout",
        ModelDispatch::Recovery => "recovery",
    }
}

fn choose(matched: bool, peer: bool, now: i64, start: i64, end: i64) -> Decision {
    if matched {
        Decision::Claim(Some(ModelDispatch::Matched))
    } else if !peer || end - start <= 3 {
        Decision::Claim(Some(ModelDispatch::Fallback))
    } else if now >= start + 3 {
        Decision::Claim(Some(ModelDispatch::Timeout))
    } else {
        Decision::Wait
    }
}

pub(crate) async fn decide(
    tx: &Transaction<'_>,
    show: &Row,
    draft: &Draft,
    node: i64,
    runner: &str,
    now: i64,
) -> Result<Decision, tokio_postgres::Error> {
    let Some(tag) = show.get::<_, Option<&str>>("preferred_model") else {
        return Ok(Decision::Claim(None));
    };
    // Recovery must get the protected programme out quickly, even when
    // another node still has an old positive model report.
    if show.get::<_, i32>("attempts") > 0 {
        return Ok(Decision::Claim(Some(ModelDispatch::Recovery)));
    }
    let required = Requirements {
        team: show.get("team"),
        room: show.get("room"),
        route: show.get("route"),
        scene: show.get("scene_digest"),
        capture: show.get("needs_capture"),
        default_actor: if show.get::<_, Option<&str>>("asset_digest").is_none() {
            show.get("default_actor_digest")
        } else {
            None
        },
        voice: show.get("required_voice"),
        speech: !draft.opening.trim().is_empty() || !draft.rundown.items.is_empty(),
        model: Some(tag),
    };
    let mut matched = false;
    let mut peer = false;
    for candidate in candidates(tx, &required, now).await? {
        if !candidate.worker.obstacles.is_empty()
            || candidate.worker.model != Some(ModelState::Present)
        {
            continue;
        }
        if candidate.worker.node == node && candidate.runner.as_deref() == Some(runner) {
            matched = true;
        } else {
            peer = true;
        }
    }
    Ok(choose(
        matched,
        peer,
        now,
        show.get("starts"),
        show.get("ends"),
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn wait_only_for_a_confirmed_peer_and_never_past_the_opening_window() {
        assert!(matches!(choose(false, true, 102, 100, 110), Decision::Wait));
        for (decision, expected) in [
            (choose(true, true, 100, 100, 110), ModelDispatch::Matched),
            (choose(false, false, 100, 100, 110), ModelDispatch::Fallback),
            (choose(false, true, 103, 100, 110), ModelDispatch::Timeout),
            (choose(false, true, 100, 100, 103), ModelDispatch::Fallback),
            (choose(true, false, 106, 100, 110), ModelDispatch::Matched),
        ] {
            assert!(matches!(decision,Decision::Claim(Some(v)) if v==expected));
            assert_eq!(receipt(Some(code(expected))), Some(expected));
        }
        assert_eq!(
            receipt(Some(code(ModelDispatch::Recovery))),
            Some(ModelDispatch::Recovery)
        );
    }
}
