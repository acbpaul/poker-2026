//! Side pots and showdown payouts.
//!
//! These are pure functions: chips in, chips out. The game engine (next piece)
//! calls them at the end of a hand. Keeping them separate makes the trickiest
//! chip accounting easy to test on its own.

use crate::Chips;
use crate::eval::HandRank;

/// One pot: an amount of chips and the seats allowed to win it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Pot {
    pub amount: Chips,
    /// Seats that are still in the hand and contributed at least this layer.
    pub eligible: Vec<usize>,
}

/// Splits everyone's total contributions into the main pot and side pots.
///
/// Inputs are indexed by seat. A seat that is not in the hand has 0 contributed
/// and `folded = true`.
///
/// How it works: every distinct contribution level among the players still in
/// the hand creates a layer. Each layer holds, from every player (including
/// folded ones, whose chips stay in the pots), the chips between the previous
/// level and this one. Only players still in the hand who reached that level can
/// win the layer. A bet nobody called ends up as a top layer with a single
/// eligible player, so he simply wins his own chips back.
pub fn build_pots(contributions: &[Chips], folded: &[bool]) -> Vec<Pot> {
    assert_eq!(
        contributions.len(),
        folded.len(),
        "one folded flag per seat"
    );
    let n = contributions.len();

    // Distinct contribution levels of players still in the hand, ascending.
    let mut levels: Vec<Chips> = Vec::new();
    for (seat, &contributed) in contributions.iter().enumerate() {
        if !folded[seat] && contributed > 0 {
            levels.push(contributed);
        }
    }
    levels.sort_unstable();
    levels.dedup();

    let mut pots = Vec::new();
    let mut previous: Chips = 0;
    for &level in &levels {
        // Chips each player put in between `previous` and `level`.
        let mut amount: Chips = 0;
        for &c in contributions {
            amount += c.min(level) - c.min(previous);
        }
        let eligible: Vec<usize> = (0..n)
            .filter(|&seat| !folded[seat] && contributions[seat] >= level)
            .collect();
        pots.push(Pot { amount, eligible });
        previous = level;
    }

    // A folded player can only have chips above the top live level in odd
    // situations; add them to the last pot so no chip is ever lost.
    if let Some(&top) = levels.last() {
        let mut extra: Chips = 0;
        for &c in contributions {
            extra += c.saturating_sub(top);
        }
        if let Some(last) = pots.last_mut() {
            last.amount += extra;
        }
    }
    pots
}

/// Pays out each pot to the best hand(s) among its eligible seats.
/// Returns the chips won by each seat.
///
/// `ranks[seat]` is `Some(rank)` for players who reached showdown and `None`
/// for folded players. Ties split the pot. When it does not divide evenly, the
/// odd chips go one at a time to the tied winners in clockwise order starting
/// with the first seat left of the button (seat numbers increase clockwise).
pub fn distribute(pots: &[Pot], ranks: &[Option<HandRank>], button: usize) -> Vec<Chips> {
    let n = ranks.len();
    let mut winnings: Vec<Chips> = vec![0; n];

    for pot in pots {
        // Best rank among eligible players who have a rank.
        let best = pot.eligible.iter().filter_map(|&seat| ranks[seat]).max();
        let mut winners: Vec<usize> = match best {
            Some(best) => pot
                .eligible
                .iter()
                .copied()
                .filter(|&seat| ranks[seat] == Some(best))
                .collect(),
            // The engine guarantees ranks for everyone still in; this branch
            // only keeps chips from vanishing if that guarantee is ever broken.
            None => pot.eligible.clone(),
        };
        if winners.is_empty() {
            continue;
        }

        // Clockwise distance from the seat left of the button decides who gets odd chips first.
        winners.sort_by_key(|&seat| (seat + n - button - 1) % n);

        let count = winners.len() as Chips;
        let share = pot.amount / count;
        let odd_chips = (pot.amount % count) as usize;
        for (i, &seat) in winners.iter().enumerate() {
            winnings[seat] += share + if i < odd_chips { 1 } else { 0 };
        }
    }
    winnings
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_util::XorShift64;

    fn pot(amount: Chips, eligible: &[usize]) -> Pot {
        Pot {
            amount,
            eligible: eligible.to_vec(),
        }
    }

    /// Only the ordering of ranks matters to `distribute`, so any number will do.
    fn rank(value: u32) -> Option<HandRank> {
        Some(HandRank::from_raw(value))
    }

    // ----- build_pots (expected values computed by hand) -----

    #[test]
    fn single_pot_when_nobody_is_all_in() {
        let pots = build_pots(&[100, 100, 100], &[false; 3]);
        assert_eq!(pots, vec![pot(300, &[0, 1, 2])]);
    }

    #[test]
    fn classic_side_pot() {
        // Seat 0 is all-in for 50; seats 1 and 2 bet 100 each.
        let pots = build_pots(&[50, 100, 100], &[false; 3]);
        assert_eq!(pots, vec![pot(150, &[0, 1, 2]), pot(100, &[1, 2])]);
    }

    #[test]
    fn several_all_in_levels() {
        let pots = build_pots(&[30, 70, 100, 100], &[false; 4]);
        assert_eq!(
            pots,
            vec![
                pot(120, &[0, 1, 2, 3]),
                pot(120, &[1, 2, 3]),
                pot(60, &[2, 3])
            ]
        );
    }

    #[test]
    fn folded_chips_stay_in_the_pot() {
        let pots = build_pots(&[100, 100, 40], &[false, false, true]);
        assert_eq!(pots, vec![pot(240, &[0, 1])]);
    }

    #[test]
    fn folded_player_between_levels() {
        // Seat 0 all-in for 20, seat 2 folded after putting in 60.
        let pots = build_pots(&[20, 100, 60, 100], &[false, false, true, false]);
        assert_eq!(pots, vec![pot(80, &[0, 1, 3]), pot(200, &[1, 3])]);
    }

    #[test]
    fn uncalled_bet_comes_back_as_a_single_eligible_pot() {
        let pots = build_pots(&[100, 40], &[false, false]);
        assert_eq!(pots, vec![pot(80, &[0, 1]), pot(60, &[0])]);
    }

    #[test]
    fn folded_chips_above_the_top_live_level_are_kept() {
        let pots = build_pots(&[50, 80], &[false, true]);
        assert_eq!(pots, vec![pot(130, &[0])]);
    }

    // ----- distribute -----

    #[test]
    fn short_stack_wins_only_the_main_pot() {
        let pots = build_pots(&[50, 100, 100], &[false; 3]);
        // Seat 0 has the best hand, then seat 1, then seat 2.
        let won = distribute(&pots, &[rank(3), rank(2), rank(1)], 0);
        assert_eq!(won, vec![150, 100, 0]);
    }

    #[test]
    fn best_hand_wins_every_pot_it_is_eligible_for() {
        let pots = build_pots(&[50, 100, 100], &[false; 3]);
        let won = distribute(&pots, &[rank(1), rank(3), rank(2)], 0);
        assert_eq!(won, vec![0, 250, 0]);
    }

    #[test]
    fn tie_splits_main_and_side_pots() {
        let pots = build_pots(&[50, 100, 100], &[false; 3]);
        let won = distribute(&pots, &[rank(1), rank(3), rank(3)], 0);
        assert_eq!(won, vec![0, 125, 125]);
    }

    #[test]
    fn odd_chip_goes_to_first_winner_left_of_the_button() {
        let pots = vec![pot(101, &[1, 3])];
        let ranks = [None, rank(5), None, rank(5)];
        // Button on seat 0: seat 1 is first clockwise.
        assert_eq!(distribute(&pots, &ranks, 0), vec![0, 51, 0, 50]);
        // Button on seat 1: clockwise order starts at seat 2, so seat 3 comes first.
        assert_eq!(distribute(&pots, &ranks, 1), vec![0, 50, 0, 51]);
    }

    #[test]
    fn remainder_of_two_chips_goes_to_the_first_two_winners() {
        let pots = vec![pot(302, &[0, 1, 2])];
        let won = distribute(&pots, &[rank(7), rank(7), rank(7)], 2);
        assert_eq!(won, vec![101, 101, 100]);
    }

    #[test]
    fn sole_eligible_player_wins_without_needing_a_rank() {
        let pots = vec![pot(100, &[2])];
        let won = distribute(&pots, &[None, None, None], 0);
        assert_eq!(won, vec![0, 0, 100]);
    }

    // ----- property: no chip is ever created or destroyed -----

    #[test]
    fn chips_are_conserved_on_random_hands() {
        let mut rng = XorShift64::new(7);
        for _ in 0..100_000 {
            let n = 2 + rng.below(5); // 2..=6 seats

            let mut folded: Vec<bool> = (0..n).map(|_| rng.below(10) < 4).collect();
            if folded.iter().all(|&f| f) {
                let survivor = rng.below(n);
                folded[survivor] = false;
            }

            let mut contributions: Vec<Chips> = (0..n).map(|_| rng.below(201) as Chips).collect();
            // Players still in the hand have always put something in.
            for (seat, c) in contributions.iter_mut().enumerate() {
                if !folded[seat] && *c == 0 {
                    *c = 1 + rng.below(200) as Chips;
                }
            }

            let pots = build_pots(&contributions, &folded);
            let total: Chips = contributions.iter().sum();
            assert_eq!(pots.iter().map(|p| p.amount).sum::<Chips>(), total);
            for p in &pots {
                assert!(!p.eligible.is_empty());
                assert!(p.eligible.iter().all(|&seat| !folded[seat]));
            }

            // Small rank range on purpose, so ties are common.
            let ranks: Vec<Option<HandRank>> = (0..n)
                .map(|seat| {
                    if folded[seat] {
                        None
                    } else {
                        rank(rng.below(4) as u32)
                    }
                })
                .collect();
            let button = rng.below(n);
            let won = distribute(&pots, &ranks, button);
            assert_eq!(won.iter().sum::<Chips>(), total);
        }
    }
}
