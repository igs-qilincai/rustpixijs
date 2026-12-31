use std::cell::Cell;

/// The generator that `tests/demos/page/takeover.js` puts in the place of `Math.random`: mulberry32.
pub struct Random(Cell<u32>);

impl Default for Random {
    fn default() -> Self {
        Self(Cell::new(Self::SEED))
    }
}

impl Random {
    const SEED: u32 = 0x5eed;

    pub fn reset(&self) {
        self.0.set(Self::SEED);
    }

    /// From 0 to 1, without 1.
    pub fn next(&self) -> f64 {
        let state = self.0.get().wrapping_add(0x6d2b_79f5);
        self.0.set(state);
        let mut value = (state ^ (state >> 15)).wrapping_mul(state | 1);
        value ^= value.wrapping_add((value ^ (value >> 7)).wrapping_mul(value | 61));
        f64::from(value ^ (value >> 14)) / 4_294_967_296.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The numbers are those of `takeover.js`.
    #[test]
    fn the_numbers_are_those_of_the_original() {
        let random = Random::default();
        let first: Vec<_> = (0..4).map(|_| random.next()).collect();
        assert_eq!(
            first,
            [
                0.7100320369936526,
                0.286336648510769,
                0.9519026265479624,
                0.10175976227037609
            ]
        );
        random.reset();
        assert_eq!(random.next(), first[0]);
    }
}
