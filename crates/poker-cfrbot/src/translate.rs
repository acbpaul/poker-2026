//! Action translation: which abstract raise does a real raise correspond to?
//!
//! The blueprint only knows a few sizes (for example "open to 3 bb" and
//! "all-in"). Opponents can raise any amount, so every real raise must be read
//! as one of the abstract raises before we can look up our strategy.
//!
//! Why pseudo-harmonic mapping (Ganzfried & Sandholm, 2013) and not "nearest
//! size": with a deterministic nearest-size rule an opponent can bet just
//! below the midpoint between two sizes and always be read as the smaller one
//! (cheap to make, treated as small). The pseudo-harmonic rule maps a size
//! between two abstract sizes A < x < B to A with probability
//!
//! ```text
//! f(x) = ((B - x) (1 + A)) / ((B - A) (1 + x))
//! ```
//!
//! and to B otherwise. f(A) = 1, f(B) = 0, f falls smoothly in between, and it
//! is derived from the bets' effect on pot odds, which is what makes it hard
//! to exploit. Sizes are measured as POT FRACTIONS, so a real 12 bb stack and
//! the blueprint's 25 bb stack are compared on the same scale.
//!
//! Design choice (agreed): a real raise is only ever mapped to an abstract
//! RAISE, never to a check or a call. Mapping a raise to a call would change
//! who acts next, and the real and abstract states would stop agreeing.

/// A raise as a fraction of the pot: the chips added BEYOND a call, divided by
/// the pot after that call. Example: small blind opens to 2.5 bb at the start
/// of a hand (pot 1.5 bb, current bet 1 bb, his street bet 0.5 bb): he adds
/// 1.5 bb beyond the call into a 2 bb pot, so the fraction is 0.75.
///
/// All amounts are in the same unit (chips or abstract units), totals for the
/// street where noted: `pot` = everything in the pot now (all streets),
/// `current_bet` = the bet to match this street, `my_street_bet` = what the
/// raiser had already put in this street, `to` = the raise-to total.
pub fn raise_fraction(pot: i64, current_bet: i64, my_street_bet: i64, to: i64) -> f64 {
    let to_call = current_bet - my_street_bet;
    let pot_after_call = pot + to_call;
    debug_assert!(pot_after_call > 0, "a pot is never empty after the blinds");
    debug_assert!(to > current_bet, "a raise must exceed the current bet");
    (to - current_bet) as f64 / pot_after_call as f64
}

/// Probability that a size `x` between the abstract sizes `a < b` is read as
/// the smaller size `a` (the pseudo-harmonic formula in the module docs).
/// Clamped to [0, 1] so that rounding at the ends cannot leak outside.
pub fn prob_smaller(a: f64, b: f64, x: f64) -> f64 {
    debug_assert!(a < b, "sizes must be strictly increasing");
    (((b - x) * (1.0 + a)) / ((b - a) * (1.0 + x))).clamp(0.0, 1.0)
}

/// Picks the abstract raise for a real raise of pot fraction `x`.
///
/// `sizes` are the pot fractions of the abstract raises available at this
/// node, strictly increasing (the betting tree already merges equal sizes).
/// `u` is a uniform random number in [0, 1): the caller owns the random
/// generator, which keeps this function pure and the bot reproducible.
/// Returns an index into `sizes`.
///
/// - At or below the smallest size: the smallest (a min-raise is read as the
///   smallest abstract raise; we never map a raise to a call).
/// - At or above the largest size: the largest.
/// - Exactly on a size: that size, with certainty.
/// - Between two neighbours: pseudo-harmonic coin flip.
pub fn map_raise(sizes: &[f64], x: f64, u: f64) -> usize {
    assert!(
        !sizes.is_empty(),
        "a node that allows a raise has at least one size"
    );
    debug_assert!(sizes.windows(2).all(|w| w[0] < w[1]), "sizes must increase");
    let last = sizes.len() - 1;
    if x <= sizes[0] {
        return 0;
    }
    if x >= sizes[last] {
        return last;
    }
    // Largest i with sizes[i] <= x; it exists and is < last because of the
    // two early returns above.
    let i = sizes.iter().rposition(|&s| s <= x).expect("x > sizes[0]");
    if sizes[i] == x {
        return i;
    }
    if u < prob_smaller(sizes[i], sizes[i + 1], x) {
        i
    } else {
        i + 1
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const EPS: f64 = 1e-12;

    #[test]
    fn raise_fraction_matches_hand_computed_preflop_cases() {
        // 25 bb, units of 100 per bb. Pot 150, current bet 100, SB has 50 in.
        assert_eq!(raise_fraction(150, 100, 50, 250), 0.75); // open to 2.5 bb
        assert_eq!(raise_fraction(150, 100, 50, 300), 1.0); // abstract open, 3 bb
        assert_eq!(raise_fraction(150, 100, 50, 2500), 12.0); // all-in, 25 bb
        assert_eq!(raise_fraction(150, 100, 50, 1200), 5.5); // 12 bb
    }

    #[test]
    fn formula_hits_its_end_points_and_hand_values() {
        assert_eq!(prob_smaller(0.5, 1.0, 0.5), 1.0);
        assert_eq!(prob_smaller(0.5, 1.0, 1.0), 0.0);
        // (0.25 * 1.5) / (0.5 * 1.75)
        assert!((prob_smaller(0.5, 1.0, 0.75) - 0.375 / 0.875).abs() < EPS);
        // The 50/50 point is (A + B + 2AB) / (A + B + 2).
        let x = (0.5 + 1.0 + 2.0 * 0.5) / (0.5 + 1.0 + 2.0);
        assert!((prob_smaller(0.5, 1.0, x) - 0.5).abs() < EPS);
        // A 12 bb raise between open (1.0) and all-in (12.0): 13 / 71.5.
        assert!((prob_smaller(1.0, 12.0, 5.5) - 13.0 / 71.5).abs() < EPS);
    }

    #[test]
    fn probability_falls_monotonically_between_the_sizes() {
        let mut previous = 1.0 + EPS;
        for k in 0..=1000 {
            let x = 1.0 + 11.0 * k as f64 / 1000.0;
            let p = prob_smaller(1.0, 12.0, x);
            assert!(p <= previous, "not monotone at x = {x}");
            previous = p;
        }
    }

    #[test]
    fn sizes_outside_or_on_the_menu_map_with_certainty() {
        let sizes = [1.0, 12.0];
        for u in [0.0, 0.5, 0.999_999] {
            assert_eq!(map_raise(&sizes, 0.75, u), 0, "below the smallest");
            assert_eq!(map_raise(&sizes, 1.0, u), 0, "exactly the smallest");
            assert_eq!(map_raise(&sizes, 12.0, u), 1, "exactly the largest");
            assert_eq!(map_raise(&sizes, 30.0, u), 1, "above the largest");
        }
        let three = [0.33, 0.75, 3.67];
        for u in [0.0, 0.999_999] {
            assert_eq!(map_raise(&three, 0.75, u), 1, "an interior size exactly");
        }
    }

    #[test]
    fn between_two_sizes_the_coin_follows_the_formula() {
        // Postflop, pot 600: small 33% and large 75%; a half-pot bet.
        let sizes = [0.33, 0.75, 3.67];
        let p = prob_smaller(0.33, 0.75, 0.5); // 0.3325 / 0.63
        assert!((p - 0.3325 / 0.63).abs() < EPS);
        assert_eq!(map_raise(&sizes, 0.5, 0.0), 0);
        assert_eq!(map_raise(&sizes, 0.5, p - 1e-9), 0);
        assert_eq!(map_raise(&sizes, 0.5, p + 1e-9), 1);
        assert_eq!(map_raise(&sizes, 0.5, 0.999_999), 1);
        // A uniform grid of u values reproduces the probability.
        let n = 100_000;
        let smaller = (0..n)
            .filter(|&k| map_raise(&[1.0, 12.0], 5.5, (k as f64 + 0.5) / n as f64) == 0)
            .count();
        assert!((smaller as f64 / n as f64 - 13.0 / 71.5).abs() < 1e-4);
    }
}
