//! Draw flags: does the hand have a flush draw and/or a straight draw?
//!
//! Rules (agreed with the user):
//! - A draw only counts if at least one of the player's HOLE cards takes part
//!   in it. A draw that exists on the board alone is shared by both players,
//!   so it is public information, not a feature of this hand.
//! - A draw only counts while the hand is still below the draw's category: a
//!   made straight has no straight draw, a made flush has neither a flush nor
//!   a straight draw. A pair plus a straight draw keeps the draw (it is still
//!   a draw to something better).
//! - Draws exist on the flop and the turn only (3 or 4 board cards). On the
//!   river there is nothing left to draw to.
//! - Gutshots count as straight draws; open-ended draws too. The `outs`
//!   helper is public so a later version can tell them apart.

use poker_core::card::Card;
use poker_core::eval::HandCategory;
use poker_core::fast::evaluate;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Draws {
    pub flush: bool,
    pub straight: bool,
}

impl Draws {
    /// 0 none, 1 flush draw, 2 straight draw, 3 both: the draw part of a bucket.
    pub fn index(self) -> usize {
        (self.flush as usize) | ((self.straight as usize) << 1)
    }
}

/// The ten five-card straight windows, as rank indexes (0 = deuce, 12 = ace).
/// The first one is the wheel, A-2-3-4-5, where the ace plays low.
const WINDOWS: [[u8; 5]; 10] = [
    [12, 0, 1, 2, 3],
    [0, 1, 2, 3, 4],
    [1, 2, 3, 4, 5],
    [2, 3, 4, 5, 6],
    [3, 4, 5, 6, 7],
    [4, 5, 6, 7, 8],
    [5, 6, 7, 8, 9],
    [6, 7, 8, 9, 10],
    [7, 8, 9, 10, 11],
    [8, 9, 10, 11, 12],
];

pub fn draws(hole: [Card; 2], board: &[Card]) -> Draws {
    if board.len() != 3 && board.len() != 4 {
        return Draws::default();
    }
    let mut all: Vec<Card> = board.to_vec();
    all.extend(hole);
    let made = evaluate(&all).category();

    // Flush draw: exactly four cards of one suit among hole + board, at least
    // one of them in the hand (five would already be a made flush).
    let flush = made < HandCategory::Flush
        && (0..4u8).any(|suit| {
            let total = all.iter().filter(|c| c.suit() == suit).count();
            let in_hand = hole.iter().filter(|c| c.suit() == suit).count();
            total == 4 && in_hand >= 1
        });

    let straight = made < HandCategory::Straight && !straight_outs(hole, board).is_empty();
    Draws { flush, straight }
}

/// Ranks that would complete a straight using at least one hole card.
pub fn straight_outs(hole: [Card; 2], board: &[Card]) -> Vec<u8> {
    let mut present = [false; 13];
    for c in board.iter().chain(hole.iter()) {
        present[c.rank() as usize] = true;
    }
    let hole_ranks = [hole[0].rank(), hole[1].rank()];
    let mut outs = Vec::new();
    for r in 0..13u8 {
        if present[r as usize] {
            continue; // a rank we already hold cannot be an out
        }
        let completes = WINDOWS.iter().any(|w| {
            w.contains(&r)
                && w.iter().all(|&x| x == r || present[x as usize])
                && w.iter().any(|x| hole_ranks.contains(x))
        });
        if completes {
            outs.push(r);
        }
    }
    outs
}

#[cfg(test)]
mod tests {
    use super::*;
    use poker_core::card::parse_cards;

    fn check(hole: &str, board: &str) -> Draws {
        let h = parse_cards(hole).unwrap();
        draws([h[0], h[1]], &parse_cards(board).unwrap())
    }
    fn d(flush: bool, straight: bool) -> Draws {
        Draws { flush, straight }
    }

    #[test]
    fn flush_draw_without_a_straight_draw() {
        // Q-J of hearts with two more hearts on the board. Ranks 2 4 9 J Q: no straight draw.
        assert_eq!(check("Qh Jh", "2h 9h 4c"), d(true, false));
    }

    #[test]
    fn open_ended_straight_draw() {
        // 8-9 with 6-7 on the board: a 5 or a ten completes it.
        assert_eq!(check("8c 9d", "6h 7s 2c"), d(false, true));
        let h = parse_cards("8c 9d").unwrap();
        let outs = straight_outs([h[0], h[1]], &parse_cards("6h 7s 2c").unwrap());
        assert_eq!(outs, vec![3, 8]); // rank indexes: 3 = five, 8 = ten
    }

    #[test]
    fn gutshot_counts_as_a_straight_draw() {
        // 9-T with 6-7 on the board: only an eight completes it.
        assert_eq!(check("9c Td", "6h 7s Kc"), d(false, true));
    }

    #[test]
    fn made_straight_has_no_straight_draw() {
        assert_eq!(check("9c Td", "6h 7s 8c"), d(false, false));
    }

    #[test]
    fn made_flush_has_no_flush_draw() {
        assert_eq!(check("Ah Kh", "2h 9h 4h"), d(false, false));
    }

    #[test]
    fn four_hearts_on_the_board_do_not_give_a_flush_draw_without_a_heart() {
        assert_eq!(check("Ac Kd", "2h 9h 4h Qh"), d(false, false));
    }

    #[test]
    fn straight_possible_only_on_the_board_is_not_our_draw() {
        // Board 5-6-7-8: a four or a nine makes a straight for anyone, but
        // K-K takes no part in it.
        assert_eq!(check("Kc Kd", "5h 6d 7c 8s"), d(false, false));
        // 2-3 does take part (a four also makes 2-3-4-5-6): that is a real draw.
        assert_eq!(check("2c 3d", "5h 6d 7c 8s"), d(false, true));
    }

    #[test]
    fn both_draws_at_once() {
        // J-T of hearts, board 9h 8c 2h: four hearts and J-T-9-8.
        assert_eq!(check("Jh Th", "9h 8c 2h"), d(true, true));
    }

    #[test]
    fn the_wheel_counts_with_the_ace_low() {
        // A-2 with 3-4 on the board: a five makes A-2-3-4-5.
        assert_eq!(check("Ac 2d", "3h 4s Kc"), d(false, true));
    }

    #[test]
    fn pair_plus_draw_keeps_the_draw() {
        // Pair of nines with a heart flush draw: still a draw.
        assert_eq!(check("9h Kh", "9c 2h 5h"), d(true, false));
    }

    #[test]
    fn no_draws_on_the_river_or_preflop() {
        assert_eq!(check("Qh Jh", "2h 9h 4h 7c 3d"), d(false, false));
        let h = parse_cards("Qh Jh").unwrap();
        assert_eq!(draws([h[0], h[1]], &[]), d(false, false));
    }

    #[test]
    fn index_encodes_the_four_states() {
        assert_eq!(d(false, false).index(), 0);
        assert_eq!(d(true, false).index(), 1);
        assert_eq!(d(false, true).index(), 2);
        assert_eq!(d(true, true).index(), 3);
    }
}
