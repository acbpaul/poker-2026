//! A playing card packed into one byte.

use std::fmt;
use std::str::FromStr;

/// Rank characters, indexed by rank value: 0 = deuce ... 12 = ace.
pub const RANK_CHARS: [char; 13] = [
    '2', '3', '4', '5', '6', '7', '8', '9', 'T', 'J', 'Q', 'K', 'A',
];
/// Suit characters, indexed by suit value (the order has no poker meaning).
pub const SUIT_CHARS: [char; 4] = ['c', 'd', 'h', 's'];

/// A card is a number 0..=51 with `index = rank * 4 + suit`.
///
/// Why one byte? Cards get copied and used as array indices millions of times
/// in simulations and solvers, so small and `Copy` matters.
/// The field is private so nobody can build an invalid card (e.g. 200).
///
/// `derive` asks the compiler to write standard trait implementations for us:
/// copying, comparing, hashing and `{:?}` debug printing.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Card(u8);

impl Card {
    pub const COUNT: usize = 52;

    /// Builds a card from rank (0..13) and suit (0..4).
    /// Returns `None` instead of panicking when the input is out of range:
    /// `Option` is Rust's way of saying "this might not exist".
    pub fn new(rank: u8, suit: u8) -> Option<Card> {
        if rank < 13 && suit < 4 {
            Some(Card(rank * 4 + suit))
        } else {
            None
        }
    }

    /// Builds a card from its 0..=51 index.
    pub fn from_index(index: u8) -> Option<Card> {
        if index < 52 { Some(Card(index)) } else { None }
    }

    /// The index 0..=51, handy for indexing arrays.
    pub fn index(self) -> usize {
        self.0 as usize
    }

    /// Rank 0 (deuce) ..= 12 (ace).
    pub fn rank(self) -> u8 {
        self.0 / 4
    }

    /// Suit 0..=3.
    pub fn suit(self) -> u8 {
        self.0 % 4
    }

    /// All 52 cards in index order.
    pub fn all() -> impl Iterator<Item = Card> {
        // `Card` (the tuple-struct constructor) doubles as a function u8 -> Card.
        (0..52u8).map(Card)
    }
}

impl fmt::Display for Card {
    /// Prints cards like "As", "Td", "2c".
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "{}{}",
            RANK_CHARS[self.rank() as usize],
            SUIT_CHARS[self.suit() as usize]
        )
    }
}

/// Error returned when text is not a valid card like "As".
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParseCardError {
    pub input: String,
}

impl fmt::Display for ParseCardError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "invalid card: {:?}", self.input)
    }
}

impl std::error::Error for ParseCardError {}

impl FromStr for Card {
    type Err = ParseCardError;

    /// Parses exactly two characters: rank (2-9, T, J, Q, K, A) then suit (c, d, h, s).
    /// Case-insensitive. Implementing `FromStr` is what makes `"As".parse::<Card>()` work.
    fn from_str(s: &str) -> Result<Card, ParseCardError> {
        let err = || ParseCardError {
            input: s.to_string(),
        };

        // Pull out exactly two characters; a third one (or a missing one) is an error.
        let mut chars = s.chars();
        let (rank_char, suit_char) = match (chars.next(), chars.next(), chars.next()) {
            (Some(r), Some(su), None) => (r, su),
            _ => return Err(err()),
        };

        // `position` returns the index of the first match, as an Option.
        // `ok_or_else` turns None into an Err, and `?` returns early on Err.
        let rank = RANK_CHARS
            .iter()
            .position(|&c| c == rank_char.to_ascii_uppercase())
            .ok_or_else(err)?;
        let suit = SUIT_CHARS
            .iter()
            .position(|&c| c == suit_char.to_ascii_lowercase())
            .ok_or_else(err)?;

        Ok(Card((rank * 4 + suit) as u8))
    }
}

/// Parses a whitespace-separated list of cards, e.g. "As Kd 7c".
pub fn parse_cards(s: &str) -> Result<Vec<Card>, ParseCardError> {
    // Collecting an iterator of Results into a Result<Vec<_>, _> stops at the first error.
    s.split_whitespace().map(str::parse::<Card>).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn display_and_parse_round_trip() {
        for card in Card::all() {
            let text = card.to_string();
            assert_eq!(
                text.parse::<Card>(),
                Ok(card),
                "round trip failed for {text}"
            );
        }
    }

    #[test]
    fn index_layout() {
        let two_clubs: Card = "2c".parse().unwrap();
        assert_eq!(two_clubs.index(), 0);
        let ace_spades: Card = "As".parse().unwrap();
        assert_eq!(ace_spades.index(), 51);
        let ace_hearts: Card = "Ah".parse().unwrap();
        assert_eq!((ace_hearts.rank(), ace_hearts.suit()), (12, 2));
        assert_eq!(Card::new(12, 3), Some(ace_spades));
        assert_eq!(Card::new(13, 0), None);
    }

    #[test]
    fn rejects_bad_input() {
        for bad in ["", "A", "1s", "Ax", "Asx", "10s"] {
            assert!(bad.parse::<Card>().is_err(), "{bad:?} should not parse");
        }
    }
}
