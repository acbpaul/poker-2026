//! A small random number generator we fully control (SplitMix64).
//!
//! Used by bots and simulations. Owning the algorithm means a seed gives the
//! same numbers forever, whatever happens to external crates. (The deck
//! shuffle uses ChaCha8; see `deck.rs`.)

const GAMMA: u64 = 0x9E37_79B9_7F4A_7C15;

/// The SplitMix64 mixing function: scrambles any 64-bit number into a
/// well-spread, unrelated-looking one. Also used to derive per-hand seeds.
pub fn splitmix64(x: u64) -> u64 {
    let mut z = x.wrapping_add(GAMMA);
    z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    z ^ (z >> 31)
}

#[derive(Clone, Debug)]
pub struct SplitMix64 {
    state: u64,
}

impl SplitMix64 {
    pub fn new(seed: u64) -> SplitMix64 {
        SplitMix64 { state: seed }
    }

    pub fn next_u64(&mut self) -> u64 {
        let out = splitmix64(self.state);
        self.state = self.state.wrapping_add(GAMMA);
        out
    }

    /// A uniformly random integer in 0..n, by rejection sampling
    /// (same idea as the deck shuffle: no modulo bias). `n` must be above 0.
    pub fn below(&mut self, n: u64) -> u64 {
        assert!(n > 0, "below(0) has no valid answer");
        let limit = u64::MAX - (u64::MAX % n);
        loop {
            let x = self.next_u64();
            if x < limit {
                return x % n;
            }
        }
    }

    /// A uniformly random integer in `low..=high`.
    pub fn range_inclusive(&mut self, low: u64, high: u64) -> u64 {
        assert!(low <= high, "empty range");
        low + self.below(high - low + 1)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The published reference sequence of SplitMix64 for seed 0, plus values
    /// computed independently in Python for other seeds.
    #[test]
    fn matches_reference_sequences() {
        let mut rng = SplitMix64::new(0);
        assert_eq!(rng.next_u64(), 0xe220a8397b1dcdaf);
        assert_eq!(rng.next_u64(), 0x6e789e6aa1b965f4);
        assert_eq!(rng.next_u64(), 0x06c45d188009454f);

        let mut rng = SplitMix64::new(42);
        assert_eq!(rng.next_u64(), 0xbdd732262feb6e95);
        assert_eq!(rng.next_u64(), 0x28efe333b266f103);
        assert_eq!(rng.next_u64(), 0x47526757130f9f52);
    }

    #[test]
    fn below_matches_python_reference() {
        let mut rng = SplitMix64::new(7);
        let values: Vec<u64> = (0..8).map(|_| rng.below(10)).collect();
        assert_eq!(values, vec![7, 4, 6, 3, 4, 5, 8, 2]);

        let mut rng = SplitMix64::new(7);
        let values: Vec<u64> = (0..5).map(|_| rng.below(1000)).collect();
        assert_eq!(values, vec![487, 804, 346, 203, 674]);
    }

    #[test]
    fn below_stays_in_range_and_is_roughly_uniform() {
        let mut rng = SplitMix64::new(1);
        assert_eq!(rng.below(1), 0);
        let mut counts = [0u32; 6];
        for _ in 0..60_000 {
            counts[rng.below(6) as usize] += 1;
        }
        // Expected 10,000 each, standard deviation about 91: allow +-500.
        for (face, &count) in counts.iter().enumerate() {
            assert!((9_500..=10_500).contains(&count), "face {face}: {count}");
        }
    }

    #[test]
    fn range_inclusive_hits_both_ends() {
        let mut rng = SplitMix64::new(3);
        let mut seen = [false; 4];
        for _ in 0..200 {
            let v = rng.range_inclusive(5, 8);
            assert!((5..=8).contains(&v));
            seen[(v - 5) as usize] = true;
        }
        assert!(seen.iter().all(|&s| s));
    }
}
