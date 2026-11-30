//! Kuhn poker: 3 cards (J < Q < K), each player antes 1 and gets one card,
//! then one round of betting (pass/bet of 1). Small enough to solve by hand,
//! so it is the first sanity check for the whole machinery.
//! Known answer: game value for player 0 is -1/18 and there are 12 infosets.

use crate::game::{Game, NodeKind};

pub struct Kuhn;

#[derive(Clone, Debug)]
pub struct KuhnState {
    /// Cards dealt so far (0 = J, 1 = Q, 2 = K); player i holds cards[i].
    cards: Vec<u8>,
    /// 'p' = pass/check/fold, 'b' = bet/call.
    history: String,
}

impl Game for Kuhn {
    type State = KuhnState;
    type Key = String;

    fn root(&self) -> KuhnState {
        KuhnState {
            cards: Vec::new(),
            history: String::new(),
        }
    }

    fn kind(&self, s: &KuhnState) -> NodeKind {
        if s.cards.len() < 2 {
            NodeKind::Chance
        } else if matches!(s.history.as_str(), "pp" | "bp" | "bb" | "pbp" | "pbb") {
            NodeKind::Terminal
        } else {
            NodeKind::Player(s.history.len() % 2)
        }
    }

    fn utility(&self, s: &KuhnState) -> f64 {
        let win = if s.cards[0] > s.cards[1] { 1.0 } else { -1.0 };
        match s.history.as_str() {
            "pp" => win,
            "bp" => 1.0,
            "pbp" => -1.0,
            _ => 2.0 * win, // "bb" and "pbb": both put in 2
        }
    }

    fn action_count(&self, s: &KuhnState) -> usize {
        if s.cards.len() < 2 {
            3 - s.cards.len()
        } else {
            2
        }
    }

    fn chance_probs(&self, s: &KuhnState) -> Vec<f64> {
        let n = self.action_count(s);
        vec![1.0 / n as f64; n]
    }

    fn apply(&self, s: &KuhnState, i: usize) -> KuhnState {
        let mut next = s.clone();
        if s.cards.len() < 2 {
            let remaining: Vec<u8> = (0..3).filter(|c| !s.cards.contains(c)).collect();
            next.cards.push(remaining[i]);
        } else {
            next.history.push(['p', 'b'][i]);
        }
        next
    }

    fn infoset(&self, s: &KuhnState, player: usize) -> String {
        format!(
            "{}:{}",
            ['J', 'Q', 'K'][s.cards[player] as usize],
            s.history
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::best_response::{Strategy, count_infosets, exploitability, game_value};
    use crate::cfr::{Cfr, Variant};
    use crate::mccfr::Mccfr;

    /// One member of Kuhn's family of equilibria; alpha in [0, 1/3] is the
    /// probability that player 0 bluffs with the jack. Index 1 = bet/call.
    fn equilibrium(alpha: f64) -> Strategy<String> {
        let third = 1.0 / 3.0;
        let mut st = Strategy::new();
        let mut put = |k: &str, p_bet: f64| {
            st.insert(k.to_string(), vec![1.0 - p_bet, p_bet]);
        };
        put("J:", alpha);
        put("Q:", 0.0);
        put("K:", 3.0 * alpha);
        put("J:pb", 0.0);
        put("Q:pb", alpha + third);
        put("K:pb", 1.0);
        put("J:p", third);
        put("Q:p", 0.0);
        put("K:p", 1.0);
        put("J:b", 0.0);
        put("Q:b", third);
        put("K:b", 1.0);
        st
    }

    #[test]
    fn has_twelve_infosets() {
        assert_eq!(count_infosets(&Kuhn), 12);
    }

    #[test]
    fn known_equilibria_have_value_minus_one_eighteenth_and_zero_exploitability() {
        for alpha in [0.0, 0.1, 1.0 / 3.0] {
            let st = equilibrium(alpha);
            assert!((game_value(&Kuhn, &st) + 1.0 / 18.0).abs() < 1e-12);
            assert!(exploitability(&Kuhn, &st) < 1e-12, "alpha {alpha}");
        }
    }

    #[test]
    fn best_response_punishes_a_bad_strategy() {
        // Always bet / always call: a best response must beat it clearly.
        let mut st = Strategy::new();
        for k in [
            "J:", "Q:", "K:", "J:pb", "Q:pb", "K:pb", "J:p", "Q:p", "K:p", "J:b", "Q:b", "K:b",
        ] {
            st.insert(k.to_string(), vec![0.0, 1.0]);
        }
        assert!(exploitability(&Kuhn, &st) > 0.5);
    }

    #[test]
    fn cfr_variants_converge() {
        let mut v = Cfr::new(&Kuhn, Variant::Vanilla);
        v.run(20_000);
        let e = exploitability(&Kuhn, &v.average_strategy());
        assert!(e < 0.01, "vanilla {e}");

        let mut p = Cfr::new(&Kuhn, Variant::Plus);
        p.run(2_000);
        let st = p.average_strategy();
        assert!(exploitability(&Kuhn, &st) < 1e-3);
        assert!((game_value(&Kuhn, &st) + 1.0 / 18.0).abs() < 1e-3);
    }

    #[test]
    fn mccfr_converges() {
        let mut m = Mccfr::new(&Kuhn, 1);
        m.run(200_000);
        assert_eq!(m.infoset_count(), 12);
        assert!(exploitability(&Kuhn, &m.average_strategy()) < 0.02);
    }
}
