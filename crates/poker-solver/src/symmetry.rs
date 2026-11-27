//! Suit symmetry: relabeling the four suits never changes a matchup's equity.
//!
//! A matchup is an ordered pair of two-card hands. All matchups that differ
//! only by a relabeling of suits form an "orbit" and share the same equity, so
//! we only need to enumerate boards for one representative per orbit.

use std::collections::HashMap;

use poker_core::card::Card;

/// One group of equivalent matchups.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Orbit {
    /// The canonical representative: [hand 1 low, hand 1 high, hand 2 low, hand 2 high]
    /// as card indices. Hand 1 is the "hero" whose equity we compute.
    pub key: [u8; 4],
    /// How many ordered (hand 1, hand 2) matchups belong to this orbit.
    pub size: u32,
}

/// All 24 ways to relabel the four suits.
pub fn suit_permutations() -> Vec<[u8; 4]> {
    let mut perms = Vec::with_capacity(24);
    for a in 0..4u8 {
        for b in 0..4u8 {
            for c in 0..4u8 {
                for d in 0..4u8 {
                    if a != b && a != c && a != d && b != c && b != d && c != d {
                        perms.push([a, b, c, d]);
                    }
                }
            }
        }
    }
    perms
}

/// The canonical form of a matchup (hand 1 vs hand 2, as card indices 0..52):
/// try every suit relabeling and keep the smallest result. Two matchups are
/// equivalent exactly when they have the same canonical form.
pub fn canonical_key(h1: [u8; 2], h2: [u8; 2], perms: &[[u8; 4]]) -> [u8; 4] {
    let mut best = [u8::MAX; 4];
    for perm in perms {
        // card index = rank * 4 + suit; relabeling only touches the suit.
        let map = |card: u8| (card / 4) * 4 + perm[(card % 4) as usize];
        let mut a = [map(h1[0]), map(h1[1])];
        let mut b = [map(h2[0]), map(h2[1])];
        // The order of the two cards inside a hand does not matter.
        a.sort_unstable();
        b.sort_unstable();
        let key = [a[0], a[1], b[0], b[1]];
        if key < best {
            best = key;
        }
    }
    best
}

/// The canonical form of the same matchup seen from the other player's side.
pub fn swapped_key(key: [u8; 4], perms: &[[u8; 4]]) -> [u8; 4] {
    canonical_key([key[2], key[3]], [key[0], key[1]], perms)
}

/// The two hands described by a key.
pub fn key_to_hands(key: [u8; 4]) -> ([Card; 2], [Card; 2]) {
    let card = |i: u8| Card::from_index(i).expect("keys hold valid card indices");
    ([card(key[0]), card(key[1])], [card(key[2]), card(key[3])])
}

/// Every two-card hand: C(52,2) = 1326 of them.
pub fn all_hands() -> Vec<[Card; 2]> {
    let cards: Vec<Card> = Card::all().collect();
    let mut hands = Vec::with_capacity(1326);
    for i in 0..cards.len() {
        for j in (i + 1)..cards.len() {
            hands.push([cards[i], cards[j]]);
        }
    }
    hands
}

/// Groups all ordered matchups of non-overlapping hands (from `hands`) into
/// orbits. Sorted by key, so the result is deterministic.
pub fn orbits_of(hands: &[[Card; 2]]) -> Vec<Orbit> {
    let perms = suit_permutations();
    let mut counts: HashMap<[u8; 4], u32> = HashMap::new();
    for &h1 in hands {
        for &h2 in hands {
            let overlap = h1[0] == h2[0] || h1[0] == h2[1] || h1[1] == h2[0] || h1[1] == h2[1];
            if overlap {
                continue; // the two players cannot hold the same card
            }
            let key = canonical_key(
                [h1[0].index() as u8, h1[1].index() as u8],
                [h2[0].index() as u8, h2[1].index() as u8],
                &perms,
            );
            *counts.entry(key).or_insert(0) += 1;
        }
    }
    let mut orbits: Vec<Orbit> = counts
        .into_iter()
        .map(|(key, size)| Orbit { key, size })
        .collect();
    orbits.sort_by_key(|o| o.key);
    orbits
}

#[cfg(test)]
mod tests {
    use super::*;
    use poker_core::rng::SplitMix64;
    use std::collections::HashSet;

    /// The eight aces and kings: a small universe for quick tests.
    fn ace_king_hands() -> Vec<[Card; 2]> {
        let cards: Vec<Card> = Card::all().filter(|c| c.rank() >= 11).collect();
        let mut hands = Vec::new();
        for i in 0..cards.len() {
            for j in (i + 1)..cards.len() {
                hands.push([cards[i], cards[j]]);
            }
        }
        hands
    }

    #[test]
    fn there_are_24_distinct_suit_permutations() {
        let perms = suit_permutations();
        assert_eq!(perms.len(), 24);
        let unique: HashSet<[u8; 4]> = perms.iter().copied().collect();
        assert_eq!(unique.len(), 24);
    }

    #[test]
    fn canonical_key_ignores_suit_relabeling_and_card_order() {
        let perms = suit_permutations();
        let hands = all_hands();
        let mut rng = SplitMix64::new(5);
        let mut checked = 0;
        while checked < 2000 {
            let h1 = hands[rng.below(hands.len() as u64) as usize];
            let h2 = hands[rng.below(hands.len() as u64) as usize];
            if h1[0] == h2[0] || h1[0] == h2[1] || h1[1] == h2[0] || h1[1] == h2[1] {
                continue;
            }
            let idx = |h: [Card; 2]| [h[0].index() as u8, h[1].index() as u8];
            let base = canonical_key(idx(h1), idx(h2), &perms);

            // Relabel suits with a random permutation.
            let perm = perms[rng.below(24) as usize];
            let map = |c: u8| (c / 4) * 4 + perm[(c % 4) as usize];
            let (a, b) = (idx(h1), idx(h2));
            let relabeled = canonical_key([map(a[0]), map(a[1])], [map(b[0]), map(b[1])], &perms);
            assert_eq!(base, relabeled);

            // Reversing the cards inside a hand changes nothing either.
            assert_eq!(base, canonical_key([a[1], a[0]], [b[1], b[0]], &perms));
            checked += 1;
        }
    }

    /// Counts computed independently in Python for the ace/king universe:
    /// 28 hands -> 420 ordered non-overlapping matchups in 27 orbits, of which
    /// 11 need computing (key below its mirror) and 5 are their own mirror.
    #[test]
    fn ace_king_orbit_counts_match_python() {
        let perms = suit_permutations();
        let orbits = orbits_of(&ace_king_hands());
        assert_eq!(orbits.len(), 27);
        assert_eq!(orbits.iter().map(|o| o.size as usize).sum::<usize>(), 420);

        let below = orbits
            .iter()
            .filter(|o| o.key < swapped_key(o.key, &perms))
            .count();
        let own_mirror = orbits
            .iter()
            .filter(|o| o.key == swapped_key(o.key, &perms))
            .count();
        assert_eq!((below, own_mirror), (11, 5));

        // Mirroring twice returns to the start, and mirror orbits have equal size.
        let sizes: std::collections::HashMap<[u8; 4], u32> =
            orbits.iter().map(|o| (o.key, o.size)).collect();
        for o in &orbits {
            let mirror = swapped_key(o.key, &perms);
            assert_eq!(swapped_key(mirror, &perms), o.key);
            assert_eq!(sizes[&mirror], o.size);
        }
    }

    #[test]
    fn keys_decode_back_to_the_hands() {
        let (h1, h2) = key_to_hands([0, 5, 10, 51]);
        assert_eq!(
            [h1[0].index(), h1[1].index(), h2[0].index(), h2[1].index()],
            [0, 5, 10, 51]
        );
    }

    /// The full universe (computed independently in Python): 1,624,350 ordered
    /// matchups in 93,769 orbits; 46,761 orbits to compute and 247 that are
    /// their own mirror, so 46,761 + 247 = 47,008 distinct unordered matchups.
    /// Takes a few seconds in release mode.
    #[test]
    #[ignore = "slow in debug; run with: cargo test --release -p poker-solver -- --ignored"]
    fn full_orbit_counts_match_python() {
        let perms = suit_permutations();
        let orbits = orbits_of(&all_hands());
        assert_eq!(orbits.len(), 93_769);
        assert_eq!(
            orbits.iter().map(|o| o.size as usize).sum::<usize>(),
            1_624_350
        );
        let below = orbits
            .iter()
            .filter(|o| o.key < swapped_key(o.key, &perms))
            .count();
        let own_mirror = orbits
            .iter()
            .filter(|o| o.key == swapped_key(o.key, &perms))
            .count();
        assert_eq!((below, own_mirror), (46_761, 247));
    }
}
