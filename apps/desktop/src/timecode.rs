//! Shared millisecond timecodes for source edits and recording review.
pub(crate) fn timestamp(ms: u64) -> String {
    format!(
        "{:02}:{:02}:{:02}.{:03}",
        ms / 3_600_000,
        ms / 60000 % 60,
        ms / 1000 % 60,
        ms % 1000
    )
}

pub(crate) fn position(text: &str) -> Result<Option<u64>, ()> {
    let text = text.trim();
    if text.is_empty() {
        return Ok(None);
    }
    let (h, rest) = text.split_once(':').ok_or(())?;
    let (m, seconds) = rest.split_once(':').ok_or(())?;
    let (s, fraction) = match seconds.split_once('.') {
        Some((s, d)) if !d.is_empty() && d.len() <= 3 => (s, d),
        Some(_) => return Err(()),
        None => (seconds, ""),
    };
    if h.is_empty()
        || h.len() > 3
        || m.len() != 2
        || s.len() != 2
        || ![h, m, s, fraction]
            .iter()
            .all(|p| p.bytes().all(|b| b.is_ascii_digit()))
    {
        return Err(());
    }
    let parse = |n: &str| n.parse::<u64>().map_err(|_| ());
    let (h, m, s) = (parse(h)?, parse(m)?, parse(s)?);
    if m >= 60 || s >= 60 {
        return Err(());
    }
    Ok(Some(
        ((h * 60 + m) * 60 + s) * 1000 + parse(&format!("{fraction:0<3}"))?,
    ))
}
