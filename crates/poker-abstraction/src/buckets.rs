//! Hand buckets: strength tier (and draw flag) on the current board.
//!
//! Strength = how the hand ranks among ALL holdings that are possible on this
//! board (every pair of cards not on the board), as a percentile. It is a
//! made-hand measure; potential is carried by the draw flag. Because the
//! population is the same for every player on a given board, one sorted list
//! per board serves everyone, and the bot at play time uses the very same code
//! as training (one version to test).
//!
//! Ties get the middle of their range: a hand that ties with 100 others in
//! the middle of the order sits at the middle of that group, not at its edge.

use crate::draws::draws;
use poker_core::card::Card;
use poker_core::eval::HandRank;
use poker_core::fast::evaluate;

/// Preflop buckets are the 169 hand classes (computed elsewhere, in poker-solver).
pub const PREFLOP_BUCKETS: usize = 169;

#[derive(Clone, Copy, Debug)]
pub struct BucketScheme {
    pub flop_tiers: usize,
    pub turn_tiers: usize,
    pub river_tiers: usize,
}

impl Default for BucketScheme {
    /// Starting sizes, to be tuned: 16 tiers flop/turn (x 4 draw states), 32 river.
    fn default() -> Self {
        Self {
            flop_tiers: 16,
            turn_tiers: 16,
            river_tiers: 32,
        }
    }
}

impl BucketScheme {
    /// Number of buckets on `street` (0 preflop, 1 flop, 2 turn, 3 river).
    pub fn bucket_count(&self, street: u8) -> usize {
        match street {
            0 => PREFLOP_BUCKETS,
            1 => self.flop_tiers * 4,
            2 => self.turn_tiers * 4,
            3 => self.river_tiers,
            _ => panic!("street must be 0..=3"),
        }
    }

    pub fn counts(&self) -> [usize; 4] {
        [0, 1, 2, 3].map(|s| self.bucket_count(s))
    }

    /// Bucket of `hole` on `board` (3 to 5 cards). `strengths` must be the
    /// `BoardStrengths` of the same board (build it once per board).
    pub fn bucket(&self, hole: [Card; 2], board: &[Card], strengths: &BoardStrengths) -> usize {
        let mut cards = board.to_vec();
        cards.extend(hole);
        let p = strengths.percentile(evaluate(&cards));
        match board.len() {
            3 => tier(p, self.flop_tiers) * 4 + draws(hole, board).index(),
            4 => tier(p, self.turn_tiers) * 4 + draws(hole, board).index(),
            5 => tier(p, self.river_tiers),
            n => panic!("board must have 3, 4 or 5 cards, got {n}"),
        }
    }
}

/// Tier 0..tiers from a percentile in [0, 1): equal-width slices.
pub fn tier(percentile: f64, tiers: usize) -> usize {
    ((percentile * tiers as f64) as usize).min(tiers - 1)
}

/// The sorted strengths of every possible holding on one board.
pub struct BoardStrengths {
    sorted: Vec<u32>,
}

impl BoardStrengths {
    pub fn new(board: &[Card]) -> Self {
        assert!(
            (3..=5).contains(&board.len()),
            "board must have 3 to 5 cards"
        );
        let free: Vec<Card> = Card::all().filter(|c| !board.contains(c)).collect();
        let mut sorted = Vec::with_capacity(free.len() * (free.len() - 1) / 2);
        let mut cards = board.to_vec();
        cards.extend([free[0], free[0]]); // placeholders for the two hole cards
        let n = board.len();
        for i in 0..free.len() {
            for j in (i + 1)..free.len() {
                cards[n] = free[i];
                cards[n + 1] = free[j];
                sorted.push(evaluate(&cards).value());
            }
        }
        sorted.sort_unstable();
        Self { sorted }
    }

    /// How many holdings are possible on this board.
    pub fn len(&self) -> usize {
        self.sorted.len()
    }

    pub fn is_empty(&self) -> bool {
        self.sorted.is_empty()
    }

    /// Share of holdings that are weaker, counting half of the ties.
    pub fn percentile(&self, rank: HandRank) -> f64 {
        let v = rank.value();
        let below = self.sorted.partition_point(|&x| x < v);
        let up_to = self.sorted.partition_point(|&x| x <= v);
        (below as f64 + 0.5 * (up_to - below) as f64) / self.sorted.len() as f64
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use poker_core::card::parse_cards;

    fn hole(s: &str) -> [Card; 2] {
        let h = parse_cards(s).unwrap();
        [h[0], h[1]]
    }

    #[test]
    fn number_of_possible_holdings_per_street() {
        // Every pair of the cards NOT on the board (hero's own cards are not
        // removed, so the population is the same for every player):
        // C(49,2), C(48,2), C(47,2).
        assert_eq!(
            BoardStrengths::new(&parse_cards("2c 7d 9h").unwrap()).len(),
            1176
        );
        assert_eq!(
            BoardStrengths::new(&parse_cards("2c 7d 9h Js").unwrap()).len(),
            1128
        );
        assert_eq!(
            BoardStrengths::new(&parse_cards("2c 7d 9h Js Kc").unwrap()).len(),
            1081
        );
    }

    #[test]
    fn royal_flush_on_the_board_ties_everybody_in_the_middle() {
        let board = parse_cards("As Ks Qs Js Ts").unwrap();
        let st = BoardStrengths::new(&board);
        let scheme = BucketScheme::default();
        // Every holding plays the board: all tie, percentile exactly 0.5.
        let mut cards = board.clone();
        cards.extend(parse_cards("2c 3d").unwrap());
        assert_eq!(st.percentile(evaluate(&cards)), 0.5);
        assert_eq!(scheme.bucket(hole("2c 3d"), &board, &st), 16);
    }

    #[test]
    fn percentile_matches_a_naive_count() {
        let board = parse_cards("Kc 9d 4h 4s 2c").unwrap();
        let st = BoardStrengths::new(&board);
        for h in ["As Ad", "Kd Qd", "9h 8h", "7c 6c", "4d 4c"] {
            let hc = hole(h);
            let mut mine = board.clone();
            mine.extend(hc);
            let my = evaluate(&mine);
            let (mut below, mut ties, mut total) = (0usize, 0usize, 0usize);
            let free: Vec<Card> = Card::all().filter(|c| !board.contains(c)).collect();
            for i in 0..free.len() {
                for j in (i + 1)..free.len() {
                    let mut other = board.clone();
                    other.extend([free[i], free[j]]);
                    let r = evaluate(&other);
                    total += 1;
                    if r < my {
                        below += 1;
                    } else if r == my {
                        ties += 1;
                    }
                }
            }
            let expected = (below as f64 + 0.5 * ties as f64) / total as f64;
            assert!((st.percentile(my) - expected).abs() < 1e-12, "{h}");
        }
    }

    #[test]
    fn stronger_hands_never_get_a_lower_tier() {
        let board = parse_cards("Kc 9d 4h 7s 2c").unwrap();
        let st = BoardStrengths::new(&board);
        let scheme = BucketScheme::default();
        // Quads of nines is hard to beat, a pair of kings is better than ace-high.
        let order = ["9h 9s", "Kd Qd", "Ad Qc", "6d 5c"];
        let buckets: Vec<usize> = order
            .iter()
            .map(|h| scheme.bucket(hole(h), &board, &st))
            .collect();
        for w in buckets.windows(2) {
            assert!(w[0] >= w[1], "{buckets:?}");
        }
        assert!(buckets[0] > buckets[3]);
    }

    #[test]
    fn tier_boundaries() {
        assert_eq!(tier(0.0, 16), 0);
        assert_eq!(tier(0.0624, 16), 0);
        assert_eq!(tier(0.0625, 16), 1);
        assert_eq!(tier(0.99999, 16), 15);
        assert_eq!(
            tier(1.0, 16),
            15,
            "a percentile of exactly 1 stays in the top tier"
        );
    }

    #[test]
    fn bucket_counts_and_ranges() {
        let s = BucketScheme::default();
        assert_eq!(s.counts(), [169, 64, 64, 32]);
        // Every possible bucket on a flop stays inside 0..64.
        let board = parse_cards("Jh Th 2c").unwrap();
        let st = BoardStrengths::new(&board);
        let free: Vec<Card> = Card::all().filter(|c| !board.contains(c)).collect();
        let mut seen = std::collections::HashSet::new();
        for i in 0..free.len() {
            for j in (i + 1)..free.len() {
                let b = s.bucket([free[i], free[j]], &board, &st);
                assert!(b < 64);
                seen.insert(b % 4);
            }
        }
        assert_eq!(seen.len(), 4, "all four draw states occur on this board");
    }

    #[test]
    fn draw_flag_lands_in_the_low_two_bits_on_flop_and_turn() {
        let s = BucketScheme::default();
        let board = parse_cards("9h 8c 2h").unwrap();
        let st = BoardStrengths::new(&board);
        assert_eq!(s.bucket(hole("Jh Th"), &board, &st) % 4, 3); // both draws
        assert_eq!(s.bucket(hole("Kd Qc"), &board, &st) % 4, 0);
    }
}
