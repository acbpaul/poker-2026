//! Hand-strength heuristics shared by the heuristic bots.

use poker_core::card::Card;

/// The Chen formula: a quick preflop strength score for two hole cards.
/// Roughly: 10+ is premium, 8+ strong, 5+ playable, below 0 is trash.
///
/// Computed in half-points so no fractions are needed, then rounded up.
pub fn chen_score(hole: [Card; 2]) -> i32 {
    let (a, b) = (hole[0].rank() as i32, hole[1].rank() as i32);
    let (high, low) = if a >= b { (a, b) } else { (b, a) };

    // Points for the highest card, doubled: A=10, K=8, Q=7, J=6, then half the pip value.
    let half_points = |rank: i32| match rank {
        12 => 20,
        11 => 16,
        10 => 14,
        9 => 12,
        r => r + 2,
    };

    let mut score = half_points(high);
    if high == low {
        // Pairs: double the card's points, with a minimum of 5 points.
        score = (score * 2).max(10);
    } else {
        if hole[0].suit() == hole[1].suit() {
            score += 4; // suited: +2 points
        }
        // Penalty for gaps between the cards (in half-points): 0, 1, 2, 4, 5+ points.
        let gap = high - low - 1;
        score -= match gap {
            0 => 0,
            1 => 2,
            2 => 4,
            3 => 8,
            _ => 10,
        };
        // Bonus for straight potential: connected or one-gapped, both below a queen.
        if gap <= 1 && high < 10 {
            score += 2;
        }
    }
    // Round half-points up to whole points.
    (score + 1).div_euclid(2)
}

#[cfg(test)]
mod tests {
    use super::*;
    use poker_core::card::parse_cards;

    fn score(text: &str) -> i32 {
        let cards = parse_cards(text).unwrap();
        chen_score([cards[0], cards[1]])
    }

    /// Expected values checked independently in Python.
    #[test]
    fn matches_known_values() {
        assert_eq!(score("As Ad"), 20);
        assert_eq!(score("Ks Kd"), 16);
        assert_eq!(score("Qs Qd"), 14);
        assert_eq!(score("Js Jd"), 12);
        assert_eq!(score("Ts Td"), 10);
        assert_eq!(score("9s 9d"), 9);
        assert_eq!(score("2s 2d"), 5);
        assert_eq!(score("As Ks"), 12);
        assert_eq!(score("As Kd"), 10);
        assert_eq!(score("As Qs"), 11);
        assert_eq!(score("As Qd"), 9);
        assert_eq!(score("Ts 9s"), 8);
        assert_eq!(score("5s 4s"), 6);
        assert_eq!(score("Qs Jd"), 7);
        assert_eq!(score("7c 2d"), -1);
    }

    #[test]
    fn order_of_the_two_cards_does_not_matter() {
        assert_eq!(score("Ks As"), score("As Ks"));
        assert_eq!(score("2d 7c"), score("7c 2d"));
    }
}
