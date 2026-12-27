//! One half-open byte range per request. Only authenticated team members
//! reach this parser, including the unsatisfiable-length response.
use super::{HeaderMap, header};

pub(super) fn requested(
    headers: &HeaderMap,
    total: u64,
    tag: &str,
) -> Result<Option<(u64, u64)>, ()> {
    let mut fields = headers.get_all(header::RANGE).iter();
    let Some(value) = fields.next() else {
        return Ok(None);
    };
    if headers.get_all(header::IF_RANGE).iter().count() > 1
        || headers
            .get(header::IF_RANGE)
            .is_some_and(|v| v.as_bytes() != tag.as_bytes())
    {
        return Ok(None);
    }
    if fields.next().is_some() || total == 0 {
        return Err(());
    }
    let (unit, text) = value.to_str().map_err(|_| ())?.split_once('=').ok_or(())?;
    if !unit.eq_ignore_ascii_case("bytes") {
        return Ok(None);
    }
    let (left, right) = text.split_once('-').ok_or(())?;
    let number = |s: &str| {
        if !s.bytes().all(|b| b.is_ascii_digit()) {
            return Err(());
        }
        s.parse::<u64>().map_err(|_| ())
    };
    let (start, end) = if left.is_empty() {
        (total.saturating_sub(number(right)?), total)
    } else {
        let start = number(left)?;
        let end = if right.is_empty() {
            total
        } else {
            number(right)?.saturating_add(1).min(total)
        };
        (start, end)
    };
    if start >= end {
        return Err(());
    }
    Ok(Some((start, end)))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn inclusive_end_suffix_and_large_offsets() {
        let total = 4_400_000_000;
        let mut h = HeaderMap::new();
        assert_eq!(requested(&h, total, "v"), Ok(None));
        for (raw, want) in [
            ("bytes=0-0", (0, 1)),
            ("bytes=4294967296-", (4_294_967_296, total)),
            ("bytes=-9", (total - 9, total)),
            ("bytes=2-18446744073709551615", (2, total)),
            ("BYTES=-9999999999", (0, total)),
        ] {
            h.insert(header::RANGE, raw.parse().unwrap());
            assert_eq!(requested(&h, total, "v"), Ok(Some(want)));
        }
        for raw in [
            "bytes=5-3",
            "bytes=-0",
            "bytes=4400000000-",
            "bytes=0-1,3-5",
            "bytes=-",
            "bytes=+2-",
            "bytes=18446744073709551616-",
        ] {
            h.insert(header::RANGE, raw.parse().unwrap());
            assert!(requested(&h, total, "v").is_err());
        }
        h.insert(header::RANGE, "bytes=10-".parse().unwrap());
        h.insert(header::IF_RANGE, "old".parse().unwrap());
        assert_eq!(requested(&h, total, "v"), Ok(None));
        h.insert(header::IF_RANGE, "v".parse().unwrap());
        assert_eq!(requested(&h, total, "v"), Ok(Some((10, total))));
        h.append(header::RANGE, "bytes=11-".parse().unwrap());
        assert!(requested(&h, total, "v").is_err());
    }
}
