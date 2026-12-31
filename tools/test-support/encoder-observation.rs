//! Numeric context for a failed rollover or deferred publishing check.
//! No room names, destination IDs, recording paths or free text.
use serde_json::Value;

pub(crate) fn opening(snapshot: &Value) -> String {
    let mut ready = 0;
    let mut count = 0;
    let mut elapsed = 0;
    for lane in snapshot["programme"]["encoder_health"]
        .as_array()
        .into_iter()
        .flatten()
    {
        let start = &lane["timing"]["opening"];
        if let (Some(usable), Some(us)) = (start["ready"].as_bool(), start["elapsed_us"].as_u64()) {
            ready += u32::from(usable);
            count += 1;
            elapsed = elapsed.max(us);
        }
    }
    if count > 0 {
        format!(" pre {ready} {count} {elapsed}")
    } else {
        String::new()
    }
}

pub(crate) fn report(snapshot: &Value) {
    let destinations = snapshot["destinations"].as_array().into_iter().flatten();
    let max = |field: &str| {
        destinations
            .clone()
            .filter_map(|d| d["quality"][field].as_u64())
            .max()
    };
    let lanes = snapshot["programme"]["encoder_health"]
        .as_array()
        .into_iter()
        .flatten();
    let cost = |lane: &&Value| {
        let peak = &lane["timing"]["peak"];
        peak["dispatch_us"]
            .as_u64()
            .unwrap_or_default()
            .saturating_add(peak["encode_us"].as_u64().unwrap_or_default())
    };
    // Keep dispatch time and encoding time from the same slowest frame.
    let peak = lanes
        .clone()
        .max_by_key(cost)
        .map(|lane| &lane["timing"]["peak"]);
    let metric = |number: Option<u64>| number.and_then(|n| i64::try_from(n).ok()).unwrap_or(-1);
    let total = |field: &str| {
        lanes.clone().next()?;
        lanes.clone().try_fold(0u64, |sum, lane| {
            sum.checked_add(lane["timing"][field].as_u64()?)
        })
    };
    let phases = peak
        .and_then(|p| serde_json::from_value::<[u32; 3]>(p["phases_us"].clone()).ok())
        .map(|[pixels, submit, wait]| format!(" vt {pixels} {submit} {wait}"))
        .unwrap_or_default();
    eprintln!(
        "Picture delivery {} {} {} {} {} {} {} {} {}{phases}{}",
        metric(snapshot["recording"]["parts"].as_u64()),
        metric(max("skipped_frames")),
        metric(max("lagged_packets")),
        metric(lanes.clone().filter_map(|v| v["skipped"].as_u64()).max()),
        metric(
            lanes
                .clone()
                .filter_map(|v| v["timing"]["late"].as_u64())
                .max()
        ),
        metric(peak.and_then(|v| v["dispatch_us"].as_u64())),
        metric(peak.and_then(|v| v["encode_us"].as_u64())),
        metric(total("reused")),
        metric(total("replies")),
        opening(snapshot)
    );
}
