//! Store exact changes between successive RGBA pictures. The first time a
//! block changes, remember its original contents for the last-to-first edge.
//! Never infer a hit from motion estimates, hashes or partial comparisons.
const BLOCK: usize = 128;
struct Change {
    index: u32,
    bytes: [u8; BLOCK],
}

#[derive(Default)]
pub(super) struct History {
    pixels: Vec<u8>,
    touched: Vec<bool>,
    updates: Vec<Vec<Change>>,
    left: usize,
}

impl History {
    pub(super) fn record(&mut self, pixels: &[u8]) -> bool {
        if self.updates.is_empty() {
            if pixels.is_empty() || pixels.len() > u32::MAX as usize {
                return false;
            }
            self.pixels.extend_from_slice(pixels);
            self.left = pixels.len() / BLOCK;
            self.updates.push(Vec::new());
            return true;
        }
        if self.pixels.len() != pixels.len() {
            return false;
        }
        if pixels == self.pixels {
            self.updates.push(Vec::new());
            return true;
        }
        // Stills can have any stride. A changing frame with an incomplete
        // final block goes through the native encoder for this entire group.
        if !pixels.len().is_multiple_of(BLOCK) {
            return false;
        }
        let blocks = pixels.len() / BLOCK;
        self.touched.resize(blocks, false);
        let mut delta = Vec::new();
        let old = self.pixels.as_chunks_mut::<BLOCK>().0;
        let new = pixels.as_chunks::<BLOCK>().0;
        for (i, (before, after)) in old.iter_mut().zip(new).enumerate() {
            if before == after {
                continue;
            }
            // Abandon dense motion early. Across the entire second, including
            // wraparound, keep no more than one picture of changed bytes.
            let first = !self.touched[i];
            let cost = 1 + usize::from(first);
            if delta.len() >= blocks / 5 || self.left < cost {
                return false;
            }
            self.left -= cost;
            let index = i as u32;
            if first {
                self.touched[i] = true;
                self.updates[0].push(Change {
                    index,
                    bytes: *before,
                });
            }
            delta.push(Change {
                index,
                bytes: *after,
            });
            *before = *after;
        }
        self.updates.push(delta);
        true
    }

    pub(super) fn still(&self) -> bool {
        self.updates.first().is_some_and(Vec::is_empty)
    }

    /// Use in sequence or restart at zero. The first update restores
    /// every block that changed, even after an interrupted comparison.
    pub(super) fn matches(&mut self, index: usize, pixels: &[u8]) -> bool {
        let old = self.pixels.as_chunks_mut::<BLOCK>().0;
        for change in &self.updates[index] {
            old[change.index as usize] = change.bytes;
        }
        self.pixels == pixels
    }
}

#[cfg(test)]
mod tests;
