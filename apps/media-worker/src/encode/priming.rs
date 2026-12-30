//! Align a new AAC encoder's first real sample to the start of an access
//! unit. Raw AAC in FLV has no sample-accurate edit list. This applies to
//! new public, private and recording-tail encoders alike.
pub(super) mod probe;
const PACKET: u32 = 1024;

pub(super) struct Priming {
    prefix: usize,
    remaining: u32,
}

impl Priming {
    pub(super) fn new(leading: u32) -> Result<Self, &'static str> {
        // The bounded tail drain supplies eight video blocks. Reserve
        // space for the final partial access unit and codec lookahead.
        if leading > 4 * PACKET {
            return Err("unexpected AAC priming length");
        }
        let remaining = leading.div_ceil(PACKET);
        Ok(Self {
            prefix: (remaining * PACKET - leading) as usize,
            remaining,
        })
    }

    pub(super) fn prefix(&self) -> usize {
        self.prefix
    }

    /// Call only after receiving a valid packet. Do not advance the
    /// programme timestamp when discarding a complete unit of pre-roll.
    pub(super) fn discard(&mut self) -> bool {
        if self.remaining == 0 {
            false
        } else {
            self.remaining -= 1;
            true
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn aac_priming_preserves_first_and_last_programme_samples() {
        for leading in [0, 1, 64, 1023, 1024, 1025, 2048, 2112, 4096] {
            for block in [1600, 1920] {
                let mut p = Priming::new(leading).unwrap();
                if leading == 2112 {
                    assert_eq!(p.prefix(), 960);
                }
                let n = block * 31;
                // A deterministic codec model with a unique marker at
                // each sample makes even a one-sample shift observable.
                let mut delayed = vec![0; leading as usize + p.prefix()];
                delayed.extend(1..=n);
                delayed.resize(delayed.len().next_multiple_of(1024), 0);
                let mut kept = Vec::new();
                for unit in delayed.as_chunks::<1024>().0 {
                    if p.discard() {
                        assert_eq!(unit, &[0; 1024]);
                    } else {
                        kept.extend_from_slice(unit);
                    }
                }
                assert!(kept[..n].iter().copied().eq(1..=n));
                assert_eq!(kept.len(), n.next_multiple_of(1024));
                assert!(kept[n..].iter().all(|&x| x == 0));
                assert!(!p.discard());
            }
        }
        assert!(Priming::new(u32::MAX).is_err());
    }
}
