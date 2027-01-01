//! A fast hash for ids, which need no protection against chosen keys.

use std::hash::{BuildHasherDefault, Hasher};

pub(crate) type IdMap<K, V> = std::collections::HashMap<K, V, BuildHasherDefault<IdHasher>>;

/// Multiplies like FxHash.
#[derive(Default)]
pub(crate) struct IdHasher(u64);

impl Hasher for IdHasher {
    fn write(&mut self, bytes: &[u8]) {
        // Lists of numbers arrive like this.
        let (words, rest) = bytes.as_chunks();
        for word in words {
            self.write_u64(u64::from_le_bytes(*word));
        }
        for byte in rest {
            self.write_u64(u64::from(*byte));
        }
    }

    fn write_u32(&mut self, value: u32) {
        self.write_u64(u64::from(value));
    }

    fn write_u64(&mut self, value: u64) {
        self.0 = (self.0.rotate_left(5) ^ value).wrapping_mul(0x517c_c1b7_2722_0a95);
    }

    fn write_usize(&mut self, value: usize) {
        self.write_u64(value as u64);
    }

    fn finish(&self) -> u64 {
        // Hash tables look at the highest bits too.
        self.0.rotate_left(20)
    }
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;
    use std::hash::BuildHasher;

    use super::*;

    /// Like the keys of bind groups: short lists of numbers that are close to each other.
    #[test]
    fn similar_keys_are_spread() {
        let build = BuildHasherDefault::<IdHasher>::default();
        let mut hashes = Vec::new();
        for layout in 0..4_u32 {
            for texture in 0..1000_u64 {
                for offset in [0_u64, 256] {
                    let entries = vec![1, offset, 256, texture, u64::MAX];
                    hashes.push(build.hash_one((layout, entries)));
                }
            }
        }
        // Tables take the lowest bits as the place, and compare the highest 7.
        for bits in [|hash: u64| hash % 1024, |hash| hash >> 57] {
            let mut counts = HashMap::new();
            for hash in &hashes {
                *counts.entry(bits(*hash)).or_insert(0) += 1;
            }
            let fair = hashes.len() / counts.len().next_power_of_two();
            let most = counts.values().max().copied().unwrap_or(0);
            assert!(most <= fair * 3, "{most} instead of {fair}");
        }
        hashes.sort_unstable();
        hashes.dedup();
        assert_eq!(hashes.len(), 8000);
    }
}
