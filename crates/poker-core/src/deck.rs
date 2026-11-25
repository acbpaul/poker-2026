//! A 52-card deck with deterministic, seedable shuffling.

use rand_chacha::ChaCha8Rng;
use rand_chacha::rand_core::{Rng, SeedableRng};

use crate::card::Card;

/// A deck that deals cards from the top, in order.
#[derive(Clone, Debug)]
pub struct Deck {
    cards: [Card; 52],
    next: usize,
}

/// A uniformly random integer in 0..n, by rejection sampling.
///
/// Why not `next_u64() % n`? The 2^64 possible outputs do not divide evenly by n,
/// so the smallest values would come up slightly more often (modulo bias).
/// Instead we only accept outputs below the largest multiple of n that fits,
/// and draw again otherwise. Rejections are astronomically rare for small n.
fn random_below(rng: &mut impl Rng, n: u64) -> u64 {
    debug_assert!(n > 0);
    let limit = u64::MAX - (u64::MAX % n);
    loop {
        let x = rng.next_u64();
        if x < limit {
            return x % n;
        }
    }
}

impl Deck {
    /// Shuffles a fresh deck with Fisher-Yates using any random number generator.
    ///
    /// We implement the shuffle ourselves (instead of calling a library's
    /// `shuffle`) so the algorithm can never change under us: the same seed
    /// must give the same deck forever, or old replays would break.
    pub fn shuffled(rng: &mut impl Rng) -> Deck {
        let mut cards: [Card; 52] =
            std::array::from_fn(|i| Card::from_index(i as u8).expect("index is below 52"));
        // Walk from the end: swap each position with a random earlier-or-equal one.
        for i in (1..52).rev() {
            let j = random_below(rng, (i + 1) as u64) as usize;
            cards.swap(i, j);
        }
        Deck { cards, next: 0 }
    }

    /// A shuffled deck determined entirely by `seed`.
    pub fn from_seed(seed: u64) -> Deck {
        let mut rng = ChaCha8Rng::seed_from_u64(seed);
        Deck::shuffled(&mut rng)
    }

    /// A deck that deals `top` first (in the given order), then the remaining
    /// cards in index order. For scenario tests with known hands and boards.
    /// Returns `None` if `top` contains the same card twice.
    pub fn stacked(top: &[Card]) -> Option<Deck> {
        let mut used = [false; 52];
        let mut cards = Vec::with_capacity(52);
        for &card in top {
            if used[card.index()] {
                return None;
            }
            used[card.index()] = true;
            cards.push(card);
        }
        for card in Card::all() {
            if !used[card.index()] {
                cards.push(card);
            }
        }
        // Vec -> fixed-size array. It can only fail if the length is not 52,
        // which cannot happen here; `.ok()?` turns the error into `None`.
        let cards: [Card; 52] = cards.try_into().ok()?;
        Some(Deck { cards, next: 0 })
    }

    /// Deals the next card, or `None` if the deck is empty.
    pub fn deal(&mut self) -> Option<Card> {
        let card = self.cards.get(self.next).copied()?;
        self.next += 1;
        Some(card)
    }

    /// How many cards have not been dealt yet.
    pub fn remaining(&self) -> usize {
        52 - self.next
    }

    /// The whole deck in deal order (for logging and tests).
    pub fn order(&self) -> &[Card; 52] {
        &self.cards
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::card::parse_cards;
    use std::collections::HashSet;

    #[test]
    fn shuffled_deck_contains_every_card_once() {
        let deck = Deck::from_seed(1);
        let unique: HashSet<Card> = deck.order().iter().copied().collect();
        assert_eq!(unique.len(), 52);
    }

    #[test]
    fn same_seed_gives_same_order() {
        assert_eq!(Deck::from_seed(99).order(), Deck::from_seed(99).order());
    }

    #[test]
    fn different_seeds_give_different_orders() {
        assert_ne!(Deck::from_seed(1).order(), Deck::from_seed(2).order());
    }

    #[test]
    fn deal_goes_in_order_then_runs_out() {
        let mut deck = Deck::from_seed(5);
        let first_three: Vec<Card> = deck.order()[..3].to_vec();
        for expected in first_three {
            assert_eq!(deck.deal(), Some(expected));
        }
        assert_eq!(deck.remaining(), 49);
        for _ in 0..49 {
            assert!(deck.deal().is_some());
        }
        assert_eq!(deck.remaining(), 0);
        assert_eq!(deck.deal(), None);
    }

    /// The shuffle for a fixed seed must never change, or old replays break.
    #[test]
    fn golden_order_is_stable() {
        let deck = Deck::from_seed(2026);
        let first: Vec<String> = deck
            .order()
            .iter()
            .take(10)
            .map(|c| c.to_string())
            .collect();
        assert_eq!(first.join(" "), "Kd 7s 9c 8d 9s Qd 6h Kc 2h 3d");
    }

    #[test]
    fn stacked_deck_deals_requested_cards_first() {
        let top = parse_cards("As Kd 7c").unwrap();
        let mut deck = Deck::stacked(&top).unwrap();

        let unique: HashSet<Card> = deck.order().iter().copied().collect();
        assert_eq!(unique.len(), 52);

        for expected in &top {
            assert_eq!(deck.deal(), Some(*expected));
        }
        // After the stacked cards, the rest follow in index order. 2c (index 0) was not used.
        assert_eq!(deck.deal().unwrap().index(), 0);

        let duplicate = parse_cards("As As").unwrap();
        assert!(Deck::stacked(&duplicate).is_none());
    }

    /// Crude bias check: over 20,000 seeded shuffles, each card should land on
    /// top about 385 times (standard deviation about 19). We allow +-100.
    #[test]
    fn shuffle_has_no_obvious_bias() {
        let mut top_counts = [0u32; 52];
        for seed in 0..20_000u64 {
            let deck = Deck::from_seed(seed);
            top_counts[deck.order()[0].index()] += 1;
        }
        for (card, &count) in top_counts.iter().enumerate() {
            assert!(
                (285..=485).contains(&count),
                "card {card} was on top {count} times"
            );
        }
    }

    /// Prints the first cards for a fixed seed, so we can pin them in a
    /// "golden" test that fails if the shuffle ever changes.
    /// Run: cargo test print_golden_order -- --ignored --nocapture
    #[test]
    #[ignore = "prints the first cards of seed 2026 so we can pin them"]
    fn print_golden_order() {
        let deck = Deck::from_seed(2026);
        let first: Vec<String> = deck
            .order()
            .iter()
            .take(10)
            .map(|c| c.to_string())
            .collect();
        println!("seed 2026 -> {}", first.join(" "));
    }
}
