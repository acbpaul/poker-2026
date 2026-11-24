//! Helpers shared by unit tests in several modules. Compiled only for tests.

use crate::card::Card;

/// Calls `f` once for every way to choose K indices out of 0..n (in increasing order).
/// `K` is a const generic: a number known at compile time, so the index
/// array can live on the stack with no allocation.
pub(crate) fn for_each_combination<const K: usize>(n: usize, mut f: impl FnMut(&[usize; K])) {
    let mut idx = [0usize; K];
    for (i, slot) in idx.iter_mut().enumerate() {
        *slot = i;
    }
    loop {
        f(&idx);
        // Find the rightmost index that can still be increased.
        let mut pos = K;
        loop {
            if pos == 0 {
                return;
            }
            pos -= 1;
            if idx[pos] != pos + n - K {
                break;
            }
        }
        idx[pos] += 1;
        for j in (pos + 1)..K {
            idx[j] = idx[j - 1] + 1;
        }
    }
}

/// A tiny deterministic random number generator (xorshift64).
/// Only for tests, so we don't need an external crate yet. The engine will use
/// an explicitly named ChaCha generator later.
pub(crate) struct XorShift64(u64);

impl XorShift64 {
    pub(crate) fn new(seed: u64) -> Self {
        // The state must never be 0, or the generator would be stuck at 0 forever.
        XorShift64(seed.max(1))
    }

    pub(crate) fn next_u64(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        self.0 = x;
        x
    }

    /// An integer in 0..n (the tiny modulo bias is irrelevant for tests).
    pub(crate) fn below(&mut self, n: usize) -> usize {
        (self.next_u64() % n as u64) as usize
    }
}

/// Draws K distinct random cards (a partial Fisher-Yates shuffle).
pub(crate) fn random_cards<const K: usize>(rng: &mut XorShift64) -> [Card; K] {
    let mut deck: [Card; 52] =
        std::array::from_fn(|i| Card::from_index(i as u8).expect("index is below 52"));
    for i in 0..K {
        // Swap a random not-yet-picked card into position i.
        let j = i + rng.below(52 - i);
        deck.swap(i, j);
    }
    std::array::from_fn(|i| deck[i])
}
