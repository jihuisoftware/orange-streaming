//! The caller holds the membership and team lock for this entire transaction.
//! Each row is an ordinary frozen booking with an independent lease and bill.
use super::{
    Api, BAD, Booking, CONFLICT, DB, Transaction, clock, lock_source, preflight, reserve_window,
};
use orange_program::team::{
    preflight::Issue,
    series::{LIMIT, Plan, Receipt, Report, Slot},
};

pub(crate) async fn inspect(tx: &Transaction<'_>, team: i64, plan: Plan) -> Api<Report> {
    let now = clock(tx).await?;
    if !plan.in_horizon(now) {
        return Err(BAD);
    }
    let (first, source) = preflight::inspect_source(tx, team, plan.first.clone(), now).await?;
    if plan.prefer_model && !first.presenter {
        return Err(BAD);
    }
    let mut later = Vec::with_capacity(plan.following.len());
    // Read the existing commitment once per month. All slots use the same
    // room, duration, output count and policy under the team lock.
    let mut base = first.estimate.clone();
    let mut prior = first.estimate.additional_fen;
    for &start in &plan.following {
        let duration = plan.first.duration_secs;
        let window = preflight::check_window(tx, team, &source, start, start + duration).await?;
        let mut issues = window.issues;
        let month = chrono::DateTime::from_timestamp(start, 0)
            .ok_or(BAD)?
            .format("%Y-%m")
            .to_string();
        if month != base.month {
            base = crate::billing::estimate(tx, team, start, duration, first.outputs).await?;
            prior = 0;
        }
        let mut estimate = base.clone();
        estimate.committed_fen = estimate.committed_fen.checked_add(prior).ok_or(DB)?;
        prior = prior.checked_add(estimate.additional_fen).ok_or(DB)?;
        if estimate.deny_over_budget && estimate.over() {
            issues.push(Issue::Budget);
        }
        later.push(Slot {
            starts: start,
            peak: window.peak,
            issues,
            estimate,
        });
    }
    Ok(Report { plan, first, later })
}

pub(super) fn keys(key: &str) -> Vec<String> {
    (1..=LIMIT)
        .map(|n| format!("series-{key}-{n:02}"))
        .collect()
}

pub(super) fn member(request: &str) -> Option<(&str, u8)> {
    let (key, ordinal) = request.strip_prefix("series-")?.split_once('-')?;
    if key.len() != 32 || !key.bytes().all(|b| b.is_ascii_hexdigit()) || ordinal.len() != 2 {
        return None;
    }
    let n = ordinal.parse::<u8>().ok()?;
    (n > 0 && usize::from(n) <= LIMIT).then_some((key, n))
}

pub(crate) async fn book(
    tx: &Transaction<'_>,
    team: i64,
    user: i64,
    plan: Plan,
    key: &str,
) -> Api<Receipt> {
    if !plan.valid() || key.len() != 32 || !key.bytes().all(|c| c.is_ascii_hexdigit()) {
        return Err(BAD);
    }
    // Single-show keys are exactly 32 hex digits. Look up every possible
    // ordinal, including the tail of a longer, previously committed batch.
    let keys = keys(key);
    let saved = tx
        .query(
            "SELECT id,room,route,revision,requested_start,ends-starts,preferred_model,request_id
        FROM os_schedules WHERE team=$1 AND creator=$2 AND request_id=ANY($3)
        ORDER BY request_id",
            &[&team, &user, &keys],
        )
        .await
        .map_err(|_| DB)?;
    let r = &plan.first;
    let count = plan.following.len() + 1;
    let mut receipt = Receipt {
        room: r.room,
        ids: Vec::with_capacity(count),
        replayed: !saved.is_empty(),
        budget_warnings: vec![],
    };
    if receipt.replayed {
        if saved.len() != count {
            return Err(CONFLICT);
        }
        for ((row, start), id) in saved.iter().zip(plan.starts()).zip(&keys) {
            let fields: [i64; 5] = [row.get(1), row.get(2), row.get(3), row.get(4), row.get(5)];
            if fields != [r.room, r.route, r.revision, start, r.duration_secs]
                || row.get::<_, Option<&str>>(6) != plan.preferred_model()
                || row.get::<_, &str>(7) != id
            {
                return Err(CONFLICT);
            }
            receipt.ids.push(row.get(0));
        }
        return Ok(receipt);
    }
    let now = clock(tx).await?;
    if !plan.in_horizon(now) {
        return Err(BAD);
    }
    let source = preflight::source(tx, team, r, now).await?;
    lock_source(tx, &source, plan.prefer_model).await?;
    for (start, request_id) in plan.starts().zip(keys) {
        let b = Booking {
            room: r.room,
            route: r.route,
            revision: r.revision,
            start,
            duration_secs: r.duration_secs,
            request_id,
            preferred_model: plan.preferred_model().map(str::to_owned),
        };
        let (id, warning) =
            reserve_window(tx, team, user, &source, &b, start, start + b.duration_secs).await?;
        receipt.ids.push(id);
        if warning.is_some() {
            receipt.budget_warnings.push(id);
        }
    }
    // A long lock wait or a slow reservation must not leave an already
    // elapsed first slot in a newly committed series.
    if r.start < clock(tx).await? {
        return Err(BAD);
    }
    Ok(receipt)
}
