//! The 169 starting-hand classes of hold'em: AA, AKs, AKo, ..., 32o, 22.
//! Classes group hands that are strategically identical before the flop.

use std::fmt;

use poker_core::card::{Card, RANK_CHARS};

pub const CLASS_COUNT: usize = 169;

/// A starting-hand class, as a number 0..169 laid out on the usual 13x13 chart:
/// index = row * 13 + col, with rows and columns being ranks (0 = deuce ... 12 = ace).
///   - pairs sit on the diagonal (row == col)
///   - suited hands above it (row = high card, col = low card; row > col)
///   - offsuit hands below it (row = low card, col = high card; row < col)
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct HandClass(u8);

fn card(rank: usize, suit: usize) -> Card {
    Card::new(rank as u8, suit as u8).expect("rank and suit are in range")
}

impl HandClass {
    pub fn all() -> impl Iterator<Item = HandClass> {
        (0..CLASS_COUNT as u8).map(HandClass)
    }

    pub fn from_index(index: usize) -> Option<HandClass> {
        if index < CLASS_COUNT {
            Some(HandClass(index as u8))
        } else {
            None
        }
    }

    pub fn index(self) -> usize {
        self.0 as usize
    }

    fn row_col(self) -> (usize, usize) {
        (self.index() / 13, self.index() % 13)
    }

    pub fn is_pair(self) -> bool {
        let (row, col) = self.row_col();
        row == col
    }

    pub fn is_suited(self) -> bool {
        let (row, col) = self.row_col();
        row > col
    }

    /// How many specific two-card hands belong to this class: 6, 4 or 12.
    pub fn combo_count(self) -> usize {
        if self.is_pair() {
            6
        } else if self.is_suited() {
            4
        } else {
            12
        }
    }

    /// The class of two specific cards (their order does not matter).
    pub fn from_cards(cards: [Card; 2]) -> HandClass {
        let (a, b) = (cards[0].rank(), cards[1].rank());
        let (high, low) = if a >= b { (a, b) } else { (b, a) };
        let suited = cards[0].suit() == cards[1].suit();
        // Pairs and suited hands: (row, col) = (high, low). Offsuit: transposed.
        let (row, col) = if high == low || suited {
            (high, low)
        } else {
            (low, high)
        };
        HandClass(row * 13 + col)
    }

    /// Every specific two-card hand in this class.
    pub fn combos(self) -> Vec<[Card; 2]> {
        let (row, col) = self.row_col();
        let mut out = Vec::new();
        if row == col {
            // Pair: choose 2 of the 4 suits.
            for s1 in 0..4 {
                for s2 in (s1 + 1)..4 {
                    out.push([card(row, s1), card(row, s2)]);
                }
            }
        } else if row > col {
            // Suited: high card is `row`, both cards share a suit.
            for s in 0..4 {
                out.push([card(row, s), card(col, s)]);
            }
        } else {
            // Offsuit: high card is `col`, the suits differ.
            for s1 in 0..4 {
                for s2 in 0..4 {
                    if s1 != s2 {
                        out.push([card(col, s1), card(row, s2)]);
                    }
                }
            }
        }
        out
    }

    /// "AA", "AKs", "T9o"...
    pub fn name(self) -> String {
        let (row, col) = self.row_col();
        if row == col {
            format!("{}{}", RANK_CHARS[row], RANK_CHARS[col])
        } else if row > col {
            format!("{}{}s", RANK_CHARS[row], RANK_CHARS[col])
        } else {
            format!("{}{}o", RANK_CHARS[col], RANK_CHARS[row])
        }
    }

    /// Parses "AA", "AKs", "T9o" (case-insensitive).
    pub fn from_name(name: &str) -> Option<HandClass> {
        let chars: Vec<char> = name.chars().collect();
        let rank_of = |c: char| RANK_CHARS.iter().position(|&r| r == c.to_ascii_uppercase());
        match chars.as_slice() {
            [a, b] => {
                let (a, b) = (rank_of(*a)?, rank_of(*b)?);
                if a == b {
                    Some(HandClass((a * 13 + a) as u8))
                } else {
                    None // two different ranks need an "s" or "o"
                }
            }
            [a, b, kind] => {
                let (a, b) = (rank_of(*a)?, rank_of(*b)?);
                if a == b {
                    return None; // pairs have no suited/offsuit suffix
                }
                let (high, low) = (a.max(b), a.min(b));
                match kind.to_ascii_lowercase() {
                    's' => Some(HandClass((high * 13 + low) as u8)),
                    'o' => Some(HandClass((low * 13 + high) as u8)),
                    _ => None,
                }
            }
            _ => None,
        }
    }
}

impl fmt::Display for HandClass {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.name())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    fn class(name: &str) -> HandClass {
        HandClass::from_name(name).unwrap_or_else(|| panic!("bad class name {name}"))
    }

    #[test]
    fn index_layout_and_names() {
        assert_eq!(class("22").index(), 0);
        assert_eq!(class("32o").index(), 1);
        assert_eq!(class("32s").index(), 13);
        assert_eq!(class("AKo").index(), 155);
        assert_eq!(class("AKs").index(), 167);
        assert_eq!(class("AA").index(), 168);
        assert_eq!(HandClass::from_index(168).unwrap().name(), "AA");
        assert_eq!(HandClass::from_index(167).unwrap().name(), "AKs");
        assert_eq!(HandClass::from_index(155).unwrap().name(), "AKo");
        assert!(HandClass::from_index(169).is_none());
    }

    #[test]
    fn all_classes_have_unique_names_that_round_trip() {
        let mut seen = HashSet::new();
        for c in HandClass::all() {
            assert!(seen.insert(c.name()), "duplicate name {}", c.name());
            assert_eq!(HandClass::from_name(&c.name()), Some(c));
        }
        assert_eq!(seen.len(), CLASS_COUNT);
    }

    #[test]
    fn combos_partition_all_1326_hands() {
        let mut all = HashSet::new();
        let (mut pairs, mut suited, mut offsuit) = (0, 0, 0);
        for c in HandClass::all() {
            let combos = c.combos();
            assert_eq!(combos.len(), c.combo_count(), "{c}");
            for hand in combos {
                assert_ne!(hand[0], hand[1]);
                assert_eq!(HandClass::from_cards(hand), c, "{c}");
                // Reversing the two cards must not change the class.
                assert_eq!(HandClass::from_cards([hand[1], hand[0]]), c);
                let mut key = [hand[0].index(), hand[1].index()];
                key.sort_unstable();
                assert!(all.insert(key), "hand listed twice");
            }
            if c.is_pair() {
                pairs += 1;
            } else if c.is_suited() {
                suited += 1;
            } else {
                offsuit += 1;
            }
        }
        assert_eq!(all.len(), 1326);
        assert_eq!((pairs, suited, offsuit), (13, 78, 78));
    }

    #[test]
    fn from_name_rejects_bad_input() {
        for bad in ["", "A", "AK", "AAs", "AKx", "1Ks", "AKsx"] {
            assert!(HandClass::from_name(bad).is_none(), "{bad:?}");
        }
        assert_eq!(HandClass::from_name("aks"), HandClass::from_name("AKs"));
    }
}
