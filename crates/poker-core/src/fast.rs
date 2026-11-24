//! Fast hand evaluator: two small lookup tables instead of 21 five-card evaluations.
//!
//! Key idea: for 5 to 7 cards, a hand is one of two kinds.
//!
//! 1. FLUSH: five or more cards share a suit. Then the best hand is always a
//!    flush or a straight flush. (Quads or a full house would need at least 3
//!    cards outside the flush suit, but 7 cards leave at most 2.) Only the
//!    ranks of the suited cards matter -> a 13-bit mask indexes the flush table.
//!
//! 2. NON-FLUSH: suits are irrelevant; only how many cards of each rank we
//!    hold matters. We turn that multiset of ranks into a unique index
//!    (combinatorial number system, see `multiset_index`).
//!
//! Every table entry is produced by the slow reference evaluator, so the fast
//! evaluator is correct as long as the keys are computed correctly, and the
//! exhaustive tests check exactly that.

use std::sync::LazyLock;

use crate::card::Card;
use crate::eval::{HandRank, evaluate_best};

// ---------------------------------------------------------------------------
// Binomial coefficients C(n, r), computed at COMPILE time.
// `const fn` can run during compilation; the loops use `while` because `for`
// is not allowed in const fn yet. Rows go to n = 19 and columns to r = 7,
// which is all we need for hands of up to 7 cards.
// ---------------------------------------------------------------------------
const BINOMIAL: [[u32; 8]; 20] = build_binomials();

const fn build_binomials() -> [[u32; 8]; 20] {
    let mut table = [[0u32; 8]; 20];
    let mut n = 0;
    while n < 20 {
        table[n][0] = 1;
        let mut r = 1;
        while r < 8 {
            if n > 0 {
                // Pascal's rule: C(n, r) = C(n-1, r-1) + C(n-1, r)
                table[n][r] = table[n - 1][r - 1] + table[n - 1][r];
            }
            r += 1;
        }
        n += 1;
    }
    table
}

/// Turns the rank counts of a hand into a unique index (the combinatorial number system).
///
/// Walk the ranks from low to high, listing each held card's rank:
/// r_0 <= r_1 <= ... <= r_(k-1). Adding the position gives c_i = r_i + i, which
/// is strictly increasing, so the c_i form a "combination" of k numbers. The sum
/// of C(c_i, i + 1) maps every such combination to a different number in
/// 0..C(12 + k, k). That is a perfect hash with no collisions and no gaps in
/// theory (a few slots go unused because no hand holds five of one rank).
fn multiset_index(rank_counts: &[u8; 13]) -> usize {
    let mut index = 0u32;
    let mut i = 0usize; // position of the current card in the sorted list
    for (rank, &count) in rank_counts.iter().enumerate() {
        for _ in 0..count {
            index += BINOMIAL[rank + i][i + 1];
            i += 1;
        }
    }
    index as usize
}

struct Tables {
    /// Indexed by the 13-bit rank mask of the suited cards.
    flush: Vec<u32>,
    /// `non_flush[k - 5]` is the table for k-card hands (k = 5, 6, 7).
    non_flush: [Vec<u32>; 3],
}

/// Built the first time it is used, then shared. `LazyLock` makes that
/// thread-safe. Building takes well under a second in release mode.
static TABLES: LazyLock<Tables> = LazyLock::new(build_tables);

fn build_tables() -> Tables {
    Tables {
        flush: build_flush_table(),
        non_flush: [
            build_non_flush_table(5),
            build_non_flush_table(6),
            build_non_flush_table(7),
        ],
    }
}

fn build_flush_table() -> Vec<u32> {
    let mut table = vec![0u32; 1 << 13];
    for mask in 0u32..(1 << 13) {
        let n_suited = mask.count_ones();
        if !(5..=7).contains(&n_suited) {
            continue; // a flush needs 5 suited cards, and we never have more than 7
        }
        // Rebuild the suited cards: one club for every rank present in the mask.
        let cards: Vec<Card> = (0..13u8)
            .filter(|&rank| mask & (1 << rank) != 0)
            .map(|rank| Card::new(rank, 0).expect("rank and suit are in range"))
            .collect();
        table[mask as usize] = evaluate_best(&cards).value();
    }
    table
}

fn build_non_flush_table(k: usize) -> Vec<u32> {
    let mut table = vec![0u32; BINOMIAL[12 + k][k] as usize];
    let mut counts = [0u8; 13];
    enumerate_multisets(0, k, &mut counts, &mut |hand_counts| {
        let cards = representative_cards(hand_counts);
        table[multiset_index(hand_counts)] = evaluate_best(&cards).value();
    });
    table
}

/// Visits every way to hold `remaining` more cards among ranks `rank..13`,
/// with at most 4 cards per rank (there are only 4 suits).
fn enumerate_multisets(
    rank: usize,
    remaining: usize,
    counts: &mut [u8; 13],
    visit: &mut impl FnMut(&[u8; 13]),
) {
    if rank == 13 {
        if remaining == 0 {
            visit(counts);
        }
        return;
    }
    for c in 0..=remaining.min(4) {
        counts[rank] = c as u8;
        enumerate_multisets(rank + 1, remaining - c, counts, visit);
    }
    counts[rank] = 0;
}

/// Builds one concrete hand with the given rank counts and NO flush.
/// Suits are dealt round-robin (0,1,2,3,0,1,2). Copies of one rank are
/// consecutive, so they get different suits, and no suit ever reaches 5 cards.
fn representative_cards(counts: &[u8; 13]) -> Vec<Card> {
    let mut cards = Vec::new();
    for (rank, &count) in counts.iter().enumerate() {
        for _ in 0..count {
            let suit = (cards.len() % 4) as u8;
            cards.push(Card::new(rank as u8, suit).expect("rank and suit are in range"));
        }
    }
    cards
}

/// Evaluates 5, 6 or 7 distinct cards with two table lookups.
///
/// Preconditions: 5 to 7 cards (checked), all distinct (NOT checked, because
/// this is the hot path; duplicates give a meaningless result).
pub fn evaluate(cards: &[Card]) -> HandRank {
    let k = cards.len();
    assert!((5..=7).contains(&k), "evaluate needs 5 to 7 cards, got {k}");

    // One pass over the cards: count ranks, count suits, and remember which
    // ranks each suit holds.
    let mut rank_counts = [0u8; 13];
    let mut suit_counts = [0u8; 4];
    let mut suit_masks = [0u16; 4];
    for card in cards {
        let rank = card.rank() as usize;
        let suit = card.suit() as usize;
        rank_counts[rank] += 1;
        suit_counts[suit] += 1;
        suit_masks[suit] |= 1 << rank;
    }

    let tables = &*TABLES;

    // With at most 7 cards, at most one suit can have 5 or more cards.
    for (suit, &count) in suit_counts.iter().enumerate() {
        if count >= 5 {
            return HandRank::from_raw(tables.flush[suit_masks[suit] as usize]);
        }
    }

    HandRank::from_raw(tables.non_flush[k - 5][multiset_index(&rank_counts)])
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::card::parse_cards;
    use crate::eval::{HandCategory, evaluate5, evaluate7};
    use crate::test_util::{XorShift64, for_each_combination, random_cards};

    #[test]
    fn binomials_have_known_values() {
        assert_eq!(BINOMIAL[5][2], 10);
        assert_eq!(BINOMIAL[17][5], 6188);
        assert_eq!(BINOMIAL[18][6], 18564);
        assert_eq!(BINOMIAL[19][7], 50388);
    }

    #[test]
    fn spot_checks() {
        let cases = [
            ("As Ks Qs Js Ts 2c 3d", HandCategory::StraightFlush),
            ("5h 4h 3h 2h Ah Kh 9c", HandCategory::StraightFlush), // wheel hidden among 6 suited cards
            ("Ah Kh 9h 5h 3h 2c 2d", HandCategory::Flush),         // flush beats the pair of deuces
            ("As Ad Ac Kh Kd 2c 3d", HandCategory::FullHouse),
            ("9c 8d 7h 6s 5c Kd Kh", HandCategory::Straight),
            ("As Ad Ac Ah Kd Kc Kh", HandCategory::FourOfAKind),
        ];
        for (text, expected) in cases {
            let hand = parse_cards(text).unwrap();
            let rank = evaluate(&hand);
            assert_eq!(rank.category(), expected, "hand {text}");
            assert_eq!(rank, evaluate_best(&hand), "hand {text}");
        }
    }

    /// All 2,598,960 five-card hands: fast must equal the reference exactly.
    #[test]
    fn matches_reference_on_all_five_card_hands() {
        let deck: Vec<Card> = Card::all().collect();
        for_each_combination::<5>(52, |idx| {
            let hand = idx.map(|i| deck[i]);
            assert_eq!(evaluate(&hand), evaluate5(&hand), "hand {hand:?}");
        });
    }

    /// Random hands of 5, 6 and 7 cards, fast vs reference.
    #[test]
    fn matches_reference_on_random_hands() {
        fn check<const K: usize>(samples: usize, seed: u64) {
            let mut rng = XorShift64::new(seed);
            for _ in 0..samples {
                let hand = random_cards::<K>(&mut rng);
                assert_eq!(evaluate(&hand), evaluate_best(&hand), "hand {hand:?}");
            }
        }
        check::<5>(100_000, 1);
        check::<6>(100_000, 2);
        check::<7>(100_000, 3);
    }

    /// All C(52,6) = 20,358,520 six-card hands. Run with:
    ///   cargo test --release -- --ignored
    #[test]
    #[ignore = "slow; run with: cargo test --release -- --ignored"]
    fn matches_reference_on_all_six_card_hands() {
        let deck: Vec<Card> = Card::all().collect();
        for_each_combination::<6>(52, |idx| {
            let hand = idx.map(|i| deck[i]);
            assert_eq!(evaluate(&hand), evaluate_best(&hand), "hand {hand:?}");
        });
    }

    /// All C(52,7) = 133,784,560 seven-card hands: the final proof.
    /// Takes a few minutes because the reference is the slow part.
    #[test]
    #[ignore = "slow; run with: cargo test --release -- --ignored"]
    fn matches_reference_on_all_seven_card_hands() {
        let deck: Vec<Card> = Card::all().collect();
        for_each_combination::<7>(52, |idx| {
            let hand = idx.map(|i| deck[i]);
            assert_eq!(evaluate(&hand), evaluate7(&hand), "hand {hand:?}");
        });
    }

    /// Speed comparison. Run with:
    ///   cargo test --release benchmark -- --ignored --nocapture
    #[test]
    #[ignore = "benchmark; run with: cargo test --release benchmark -- --ignored --nocapture"]
    fn benchmark_fast_vs_reference() {
        use std::hint::black_box;
        use std::time::Instant;

        let mut rng = XorShift64::new(42);
        let hands: Vec<[Card; 7]> = (0..1_000_000)
            .map(|_| random_cards::<7>(&mut rng))
            .collect();

        // Touch the tables once so building them is not part of the timing.
        black_box(evaluate(&hands[0]));

        // Summing the results (and black_box) stops the compiler from
        // deleting work whose result is never used.
        let start = Instant::now();
        let mut checksum = 0u64;
        for hand in &hands {
            checksum += evaluate(hand).value() as u64;
        }
        let fast_secs = start.elapsed().as_secs_f64();
        black_box(checksum);

        let reference_hands = &hands[..200_000];
        let start = Instant::now();
        let mut checksum = 0u64;
        for hand in reference_hands {
            checksum += evaluate7(hand).value() as u64;
        }
        let reference_secs = start.elapsed().as_secs_f64();
        black_box(checksum);

        let fast_rate = hands.len() as f64 / fast_secs;
        let reference_rate = reference_hands.len() as f64 / reference_secs;
        println!("fast:      {:>14.0} hands/s", fast_rate);
        println!("reference: {:>14.0} hands/s", reference_rate);
        println!("speedup:   {:>14.1}x", fast_rate / reference_rate);
    }
}
