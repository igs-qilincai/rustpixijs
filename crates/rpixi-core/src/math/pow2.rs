// Ported from PixiJS v8.24.0 src/maths/misc/pow2.ts (MIT, see THIRD_PARTY_NOTICES.md).

/// Rounds up to the next power of two. Zero gives 1, and values above 2^31 give 0.
pub fn next_pow2(value: u32) -> u32 {
    value.checked_next_power_of_two().unwrap_or(0)
}

/// Whether `value` is a power of two.
pub fn is_pow2(value: u32) -> bool {
    value.is_power_of_two()
}

/// Base 2 logarithm, rounded down. Zero gives 0.
pub fn log2(value: u32) -> u32 {
    value.checked_ilog2().unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn matches_the_upstream_bit_operations() {
        for (value, next, power, log) in [
            (0, 1, false, 0),
            (1, 1, true, 0),
            (2, 2, true, 1),
            (3, 4, false, 1),
            (255, 256, false, 7),
            (256, 256, true, 8),
            (257, 512, false, 8),
            (0x8000_0000, 0x8000_0000, true, 31),
            (0x8000_0001, 0, false, 31),
        ] {
            assert_eq!(next_pow2(value), next, "next_pow2({value})");
            assert_eq!(is_pow2(value), power, "is_pow2({value})");
            assert_eq!(log2(value), log, "log2({value})");
        }
    }
}
