//! Keep a retry bound to the live output. The show row lock in enqueue()
//! serializes competing operators. We retain the normal cue hash after its
//! payload is cleared so the same wait cannot be claimed twice.
use super::{Api, DB, Digest, LiveCue, Sha256, StatusCode, Transaction, Value};
use orange_program::{
    team::retry::{Offer, Wait},
    viewing::Delivery,
};

fn offer(
    status: &Value,
    show: i64,
    generation: i32,
    destination: &str,
    age_ms: i64,
) -> Option<Offer> {
    if status["retry_output_version"] != 1 {
        return None;
    }
    let lanes = status["delivery"].as_array()?;
    let mut matching = lanes.iter().filter(|v| v["destination"] == destination);
    let lane = matching.next()?;
    if matching.next().is_some() || lane["state"] != "retrying" {
        return None;
    }
    let ticket = lane["retry_ticket"].as_u64()?;
    let wait = Wait {
        show,
        generation,
        destination: destination.into(),
        ticket,
    };
    if !wait.valid_for(show, generation, destination)
        || lanes.iter().filter(|v| v["retry_ticket"] == ticket).count() != 1
    {
        return None;
    }
    let mut result = Offer {
        wait,
        remaining_ms: lane["retry_in_ms"].as_u64()?,
    };
    result.remaining_ms = result.remaining(u64::try_from(age_ms).ok()?)?;
    Some(result)
}

pub(super) async fn admit(
    tx: &Transaction<'_>,
    show: i64,
    generation: i32,
    wait: &Wait,
    hash: &[u8],
) -> Api<i64> {
    let row = tx.query_opt(
        "SELECT value::text, floor(extract(epoch FROM clock_timestamp()-received_at)*1000)::bigint
          FROM os_control_status WHERE schedule=$1 AND generation=$2 AND NOT EXISTS (
              SELECT 1 FROM os_live_cues WHERE schedule=$1 AND generation=$2 AND kind='retry_output' AND hash=$3)",
        &[&show, &generation, &hash],
    ).await.map_err(|_| DB)?;
    if let Some(r) = row
        && let Ok(status) = serde_json::from_str::<Value>(r.get(0))
        && let Some(v) = offer(&status, show, generation, &wait.destination, r.get(1))
        && v.wait == *wait
    {
        Ok(v.remaining_ms as i64)
    } else {
        Err(StatusCode::CONFLICT)
    }
}

pub(super) async fn attach(
    tx: &Transaction<'_>,
    show: i64,
    generation: i32,
    status: &Value,
    age_ms: Option<i64>,
    delivery: &mut [Delivery],
) -> Api<()> {
    let Some(age) = age_ms else { return Ok(()) };
    let mut offered = Vec::new();
    for (i, target) in delivery.iter().enumerate() {
        if let Some(retry) = offer(status, show, generation, &target.destination, age) {
            let cue = LiveCue::RetryOutput {
                wait: retry.wait.clone(),
            };
            let hash = Sha256::digest(serde_json::to_vec(&cue).map_err(|_| DB)?).to_vec();
            offered.push((i, hash, retry));
        }
    }
    if offered.is_empty() {
        return Ok(());
    }
    let hashes: Vec<_> = offered.iter().map(|(_, hash, _)| hash.as_slice()).collect();
    let used = tx.query(
        "SELECT hash FROM os_live_cues WHERE schedule=$1 AND generation=$2 AND kind='retry_output'
         AND hash=ANY($3::bytea[])",
        &[&show, &generation, &hashes],
    ).await.map_err(|_|DB)?;
    for (i, hash, retry) in offered {
        if !used.iter().any(|row| row.get::<_, &[u8]>(0) == hash) {
            delivery[i].retry = Some(retry);
        }
    }
    Ok(())
}

pub(super) fn current(status: &Value, show: i64, generation: i32, wait: &Wait) -> bool {
    offer(status, show, generation, &wait.destination, 0).is_some_and(|v| v.wait == *wait)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    fn sample() -> Value {
        json!({"retry_output_version":1,"delivery":[
            {"destination":"wide","state":"retrying","retry_in_ms":3000,"retry_ticket":7},
            {"destination":"tall","state":"sending"}]})
    }
    #[test]
    fn only_a_unique_current_wait_from_a_capable_node_can_be_claimed() {
        let mut status = sample();
        let wait = offer(&status, 2, 1, "wide", 1100).unwrap();
        assert_eq!(wait.remaining_ms, 1900);
        assert!(current(&status, 2, 1, &wait.wait));
        assert!(!current(&status, 2, 2, &wait.wait));
        assert!(!current(&status, 1, 1, &wait.wait));
        assert!(offer(&status, 2, 1, "wide", 3000).is_none());
        assert!(offer(&status, 2, 1, "wide", -1).is_none());
        assert!(offer(&status, 2, 1, "tall", 0).is_none());
        status["delivery"][0]["retry_ticket"] = 8.into();
        assert!(!current(&status, 2, 1, &wait.wait));
        status["delivery"][1]["retry_ticket"] = 8.into();
        assert!(offer(&status, 2, 1, "wide", 0).is_none());
        status["delivery"][1]["retry_ticket"] = 9.into();
        status["delivery"][1]["destination"] = "wide".into();
        assert!(offer(&status, 2, 1, "wide", 0).is_none());
    }
    #[test]
    fn an_old_supervisor_or_a_recovered_output_never_offers_retry() {
        let mut status = sample();
        let wait = offer(&status, 2, 1, "wide", 0).unwrap().wait;
        status["retry_output_version"] = Value::Null;
        status["worker_retry_version"] = 1.into();
        assert!(!current(&status, 2, 1, &wait));
        status = sample();
        for state in ["sending", "connecting", "waiting_keyframe", "stopped"] {
            status["delivery"][0]["state"] = state.into();
            assert!(!current(&status, 2, 1, &wait));
        }
        status = sample();
        for ticket in [json!(0), json!(-1), json!(null), json!("7")] {
            status["delivery"][0]["retry_ticket"] = ticket;
            assert!(offer(&status, 2, 1, "wide", 0).is_none());
        }
    }
}
