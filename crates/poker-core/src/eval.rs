//! Reference hand evaluator: slow but written to be obviously correct.
//! The fast evaluator we build later is validated against this one.

use crate::card::Card;

/// Hand categories. Declaration order IS the strength order, because
/// `derive(PartialOrd, Ord)` on an enum compares by position in the list.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum HandCategory {
    HighCard,
    Pair,
    TwoPair,
    ThreeOfAKind,
    Straight,
    Flush,
    FullHouse,
    FourOfAKind,
    StraightFlush,
}

/// Strength of a hand as one integer: a bigger number means a better hand.
///
/// Layout (low bits last): [category: bits 20+] [5 tiebreak ranks, 4 bits each].
/// Two hands tie exactly when their numbers are equal, so comparing hands is a
/// single integer comparison. That is what makes this fast to use in solvers.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct HandRank(u32);

const CATEGORY_SHIFT: u32 = 20;

impl HandRank {
    /// The raw number (higher = stronger).
    pub fn value(self) -> u32 {
        self.0
    }

    /// Rebuilds a HandRank from a raw value previously produced by `value()`.
    /// `pub(crate)` means "visible inside this crate only", so code outside
    /// cannot forge ranks, but the fast evaluator can fill its tables.
    pub(crate) fn from_raw(value: u32) -> HandRank {
        HandRank(value)
    }

    pub fn category(self) -> HandCategory {
        match self.0 >> CATEGORY_SHIFT {
            0 => HandCategory::HighCard,
            1 => HandCategory::Pair,
            2 => HandCategory::TwoPair,
            3 => HandCategory::ThreeOfAKind,
            4 => HandCategory::Straight,
            5 => HandCategory::Flush,
            6 => HandCategory::FullHouse,
            7 => HandCategory::FourOfAKind,
            8 => HandCategory::StraightFlush,
            // Only `pack` creates HandRanks and it always writes 0..=8.
            _ => unreachable!("HandRank with invalid category"),
        }
    }
}

/// Packs a category and its tiebreak ranks (most important first) into a HandRank.
/// Unused tiebreak slots stay 0. That's safe because hands in the same
/// category always have the same number of tiebreakers.
fn pack(category: HandCategory, tiebreak: &[u8]) -> HandRank {
    let mut value = (category as u32) << CATEGORY_SHIFT;
    for (i, &rank) in tiebreak.iter().enumerate() {
        value |= (rank as u32) << (16 - 4 * i);
    }
    HandRank(value)
}

/// If the rank bitmask (bit r set = rank r present) is five consecutive
/// ranks, returns the rank of the top card. Ace-low ("wheel") counts as five-high.
fn straight_top(mask: u16) -> Option<u8> {
    // Try the highest straight first: ten..ace (top = 12) down to two..six (top = 4).
    for top in (4..=12u8).rev() {
        if mask == 0b11111u16 << (top - 4) {
            return Some(top);
        }
    }
    // Wheel: A,2,3,4,5 -> ace is bit 12, the others are bits 0..=3. Top card is the five (rank 3).
    if mask == (1 << 12) | 0b1111 {
        return Some(3);
    }
    None
}

/// Evaluates exactly five distinct cards.
///
/// Precondition: the cards are distinct (a duplicate would be a bug in the
/// caller; it triggers the `unreachable!` below instead of a silent wrong answer).
pub fn evaluate5(cards: &[Card; 5]) -> HandRank {
    let first_suit = cards[0].suit();
    let is_flush = cards.iter().all(|c| c.suit() == first_suit);

    // How many cards of each rank we hold.
    let mut rank_counts = [0u8; 13];
    for card in cards {
        rank_counts[card.rank() as usize] += 1;
    }

    // Build (a) a bitmask of present ranks for straight detection and
    // (b) groups of (count, rank) for pair/trips/quads detection.
    let mut rank_mask: u16 = 0;
    let mut groups = [(0u8, 0u8); 5];
    let mut n_groups = 0;
    for rank in 0..13u8 {
        let count = rank_counts[rank as usize];
        if count > 0 {
            rank_mask |= 1 << rank;
            groups[n_groups] = (count, rank);
            n_groups += 1;
        }
    }
    // Sort descending by (count, rank): biggest group first, and within equal
    // counts the higher rank first. Tuples compare element by element.
    groups[..n_groups].sort_unstable_by(|a, b| b.cmp(a));

    let rank_of = |i: usize| groups[i].1;
    let pattern = [
        groups[0].0,
        groups[1].0,
        groups[2].0,
        groups[3].0,
        groups[4].0,
    ];

    match pattern {
        [4, 1, 0, 0, 0] => pack(HandCategory::FourOfAKind, &[rank_of(0), rank_of(1)]),
        [3, 2, 0, 0, 0] => pack(HandCategory::FullHouse, &[rank_of(0), rank_of(1)]),
        [3, 1, 1, 0, 0] => pack(
            HandCategory::ThreeOfAKind,
            &[rank_of(0), rank_of(1), rank_of(2)],
        ),
        [2, 2, 1, 0, 0] => pack(HandCategory::TwoPair, &[rank_of(0), rank_of(1), rank_of(2)]),
        [2, 1, 1, 1, 0] => pack(
            HandCategory::Pair,
            &[rank_of(0), rank_of(1), rank_of(2), rank_of(3)],
        ),
        [1, 1, 1, 1, 1] => {
            // Five different ranks: could be high card, flush, straight or straight flush.
            let ranks = [rank_of(0), rank_of(1), rank_of(2), rank_of(3), rank_of(4)];
            match (straight_top(rank_mask), is_flush) {
                (Some(top), true) => pack(HandCategory::StraightFlush, &[top]),
                (Some(top), false) => pack(HandCategory::Straight, &[top]),
                (None, true) => pack(HandCategory::Flush, &ranks),
                (None, false) => pack(HandCategory::HighCard, &ranks),
            }
        }
        _ => unreachable!("impossible rank pattern: duplicate cards in hand?"),
    }
}

/// Evaluates seven distinct cards (2 hole + 5 board): the best of all 21
/// five-card subsets. Slow on purpose, because it is easy to trust.
pub fn evaluate7(cards: &[Card; 7]) -> HandRank {
    let mut best = HandRank(0);
    // Choose which two cards to leave out: 7*6/2 = 21 ways.
    for skip_a in 0..6 {
        for skip_b in (skip_a + 1)..7 {
            let mut five = [cards[0]; 5];
            let mut n = 0;
            for (idx, &card) in cards.iter().enumerate() {
                if idx != skip_a && idx != skip_b {
                    five[n] = card;
                    n += 1;
                }
            }
            // `max` works because HandRank implements Ord.
            best = best.max(evaluate5(&five));
        }
    }
    best
}
/// Evaluates 5, 6 or 7 distinct cards: the best of all 5-card subsets.
/// Slow and obviously correct, just like `evaluate7`. The fast evaluator's
/// tables are generated with it, and tests compare against it.
pub fn evaluate_best(cards: &[Card]) -> HandRank {
    let n = cards.len();
    assert!((5..=7).contains(&n), "need 5 to 7 cards, got {n}");

    let mut best = HandRank(0);
    // Every subset of the cards is a bitmask; keep the ones with exactly 5 bits set.
    for subset in 0u32..(1 << n) {
        if subset.count_ones() != 5 {
            continue;
        }
        let mut five = [cards[0]; 5];
        let mut k = 0;
        for (i, &card) in cards.iter().enumerate() {
            if subset & (1 << i) != 0 {
                five[k] = card;
                k += 1;
            }
        }
        best = best.max(evaluate5(&five));
    }
    best
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::card::parse_cards;
    use std::collections::HashSet;

    fn hand5(s: &str) -> [Card; 5] {
        parse_cards(s).unwrap().try_into().unwrap()
    }

    fn hand7(s: &str) -> [Card; 7] {
        parse_cards(s).unwrap().try_into().unwrap()
    }

    fn beats(winner: &str, loser: &str) {
        assert!(
            evaluate5(&hand5(winner)) > evaluate5(&hand5(loser)),
            "{winner} should beat {loser}"
        );
    }

    use crate::test_util::for_each_combination;

    #[test]
    fn recognises_all_categories() {
        let cases = [
            ("As Kd 9c 5h 3s", HandCategory::HighCard),
            ("Qs Kd Ac 2h 3s", HandCategory::HighCard), // no wrap-around straight
            ("As Ad 9c 5h 3s", HandCategory::Pair),
            ("As Ad 9c 9h 3s", HandCategory::TwoPair),
            ("As Ad Ac 5h 3s", HandCategory::ThreeOfAKind),
            ("9s 8d 7c 6h 5s", HandCategory::Straight),
            ("As 2d 3c 4h 5s", HandCategory::Straight), // wheel
            ("As Kd Qc Jh Ts", HandCategory::Straight), // broadway
            ("As Ks 9s 5s 3s", HandCategory::Flush),
            ("As Ad Ac 5h 5s", HandCategory::FullHouse),
            ("As Ad Ac Ah 3s", HandCategory::FourOfAKind),
            ("9h 8h 7h 6h 5h", HandCategory::StraightFlush),
            ("5h 4h 3h 2h Ah", HandCategory::StraightFlush), // steel wheel
        ];
        for (text, expected) in cases {
            assert_eq!(evaluate5(&hand5(text)).category(), expected, "hand {text}");
        }
    }

    #[test]
    fn ordering_and_ties() {
        beats("2s 3d 4c 5h 6s", "As 2d 3c 4h 5s"); // six-high straight > wheel
        beats("As Kd Qc Jh Ts", "2s 3d 4c 5h 6s"); // broadway > six-high straight
        beats("9h 8h 7h 6h 5h", "As Ks 9s 5s 3s"); // straight flush > flush
        beats("Ah Ad Kc 7s 2d", "Ac As Qc Jd Th"); // pair of aces: kicker K beats Q
        beats("Kc Ks 3h 3d As", "Kh Kd 3c 3s 2d"); // two pair: kicker decides
        beats("3c 3d 3h 2s 2d", "2c 2h 2s Ad Ac"); // trips rank beats pair rank in full houses
        beats("As Ad Ac Ah 3s", "Ks Kd Kc Kh Qs"); // quads vs lower quads
        // Same ranks, different suits (no flush): exact tie.
        assert_eq!(
            evaluate5(&hand5("As Kd Qc Jh 9s")),
            evaluate5(&hand5("Ah Ks Qd Jc 9d"))
        );
    }

    #[test]
    fn seven_card_picks_best_five() {
        // Quads of deuces beat the full house also hidden in these seven cards.
        let quads = evaluate7(&hand7("2c 2d 2h 2s 3c 3d 3h"));
        assert_eq!(quads.category(), HandCategory::FourOfAKind);
        assert_eq!(quads, evaluate5(&hand5("2c 2d 2h 2s 3c")));

        // Three pairs: the best five are the top two pairs plus the best kicker.
        let three_pair = evaluate7(&hand7("As Ad Kc Kd Qh Qs 2c"));
        assert_eq!(three_pair, evaluate5(&hand5("As Ad Kc Kd Qh")));

        // Royal flush on the board: both players play the board and tie.
        assert_eq!(
            evaluate7(&hand7("As Ks Qs Js Ts 2c 3d")),
            evaluate7(&hand7("As Ks Qs Js Ts 9c 9d"))
        );
    }

    /// Ground truth: all C(52,5) = 2,598,960 hands. Known category counts, and
    /// exactly 7,462 distinct hand strengths exist in five-card poker.
    #[test]
    fn exhaustive_five_card_hands() {
        let deck: Vec<Card> = Card::all().collect();
        let mut counts = [0u64; 9];
        let mut distinct: HashSet<HandRank> = HashSet::new();

        for_each_combination::<5>(52, |idx| {
            let hand = idx.map(|i| deck[i]);
            let rank = evaluate5(&hand);
            counts[rank.category() as usize] += 1;
            distinct.insert(rank);
        });

        // Order: high card, pair, two pair, trips, straight, flush, full house, quads, straight flush.
        assert_eq!(
            counts,
            [
                1_302_540, 1_098_240, 123_552, 54_912, 10_200, 5_108, 3_744, 624, 40
            ]
        );
        assert_eq!(distinct.len(), 7462);
    }

    #[test]
    fn evaluate_best_agrees_with_evaluate7() {
        for text in [
            "As Ks Qs Js Ts 2c 3d",
            "2c 2d 2h 2s 3c 3d 3h",
            "As Ad Kc Kd Qh Qs 2c",
            "9c 8d 7h 6s 2c Kd Kh",
        ] {
            let hand = hand7(text);
            assert_eq!(evaluate_best(&hand), evaluate7(&hand), "hand {text}");
        }
        // Five cards: only one subset exists, so it must equal evaluate5.
        let five = hand5("As Kd Qc Jh 9s");
        assert_eq!(evaluate_best(&five), evaluate5(&five));
    }

    /// Ground truth for seven cards: all C(52,7) = 133,784,560 hands.
    /// Slow (minutes), so it is skipped by default. Run it with:
    ///   cargo test --release -- --ignored
    #[test]
    #[ignore = "takes minutes; run with: cargo test --release -- --ignored"]
    fn exhaustive_seven_card_hands() {
        let deck: Vec<Card> = Card::all().collect();
        let mut counts = [0u64; 9];

        for_each_combination::<7>(52, |idx| {
            let hand = idx.map(|i| deck[i]);
            counts[evaluate7(&hand).category() as usize] += 1;
        });

        assert_eq!(
            counts,
            [
                23_294_460, 58_627_800, 31_433_400, 6_461_620, 6_180_020, 4_047_644, 3_473_184,
                224_848, 41_584
            ]
        );
    }
}
