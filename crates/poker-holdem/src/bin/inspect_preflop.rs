//! Prints what a checkpoint learned for the first preflop decisions, to judge
//! the strategy by eye (and to test hypotheses such as "is it tight or loose").
//!
//! cargo run --release -p poker-holdem --bin inspect_preflop -- <checkpoint.bin> [--all]
//!
//! Without --all: only the action frequencies summed over all hands (weighted
//! by how many card combinations each hand class has). With --all: one line
//! per hand class for the small blind's first decision as well.
//!
//! --regrets-csv: instead of the report, print one CSV row per hand class for
//! the small blind's first decision, with the average ADVANTAGE of each action
//! (cumulative regret / number of updates, in big blinds) next to the average
//! strategy. Why this works only at the root: each iteration deals once and
//! both traversals share the deal, so the root infoset of the dealt class is
//! visited exactly twice per iteration: once as the traversing player (regret
//! update) and once as the opponent (strategy-sum update). Updates = visits / 2.
//! Regret of action a = sum over updates of (value of a - value of the mixed
//! strategy played then), so the DIFFERENCE between two actions' advantages is
//! the average value gap between them over the run (against the opponent's
//! evolving strategy). A gap near zero means the two actions are (nearly)
//! indifferent and the mix between them is free to drift.

use poker_abstraction::betting::{Action, BettingConfig, BettingState, Size};
use poker_abstraction::history::history_key;
use poker_cfr::cfr::normalise;
use poker_holdem::checkpoint;
use poker_holdem::game::HoldemKey;
use poker_solver::classes::HandClass;
use std::path::Path;

fn label(a: Action) -> String {
    match a {
        Action::Fold => "fold".into(),
        Action::Check => "check".into(),
        Action::Call => "call".into(),
        Action::Raise {
            size: Size::AllIn, ..
        } => "all-in".into(),
        Action::Raise { to, .. } => format!("raise to {:.1} bb", to as f64 / 100.0),
    }
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let Some(path) = args.first() else {
        eprintln!("usage: inspect_preflop <checkpoint.bin> [--all]");
        std::process::exit(2);
    };
    let all = args.iter().any(|a| a == "--all");
    let cp = checkpoint::read(Path::new(path)).expect("cannot read checkpoint");
    if args.iter().any(|a| a == "--regrets-csv") {
        print_root_regrets_csv(&cp);
        return;
    }
    let c = &cp.config;
    println!(
        "{} bb, {} history, {} iterations (epoch {}), {} infosets\n",
        c.stack_bb,
        c.mode.name(),
        cp.iterations,
        cp.epoch,
        cp.table.len()
    );

    let cfg = BettingConfig::heads_up(c.stack_bb);
    let root = BettingState::new(cfg);
    let open = root.legal_actions().into_iter().find(|a| {
        matches!(
            a,
            Action::Raise {
                size: Size::Open,
                ..
            }
        )
    });
    let mut nodes: Vec<(String, BettingState)> =
        vec![("small blind, first action".into(), root.clone())];
    nodes.push(("big blind after a limp".into(), root.apply(Action::Call)));
    if let Some(open) = open {
        nodes.push(("big blind facing the 3 bb open".into(), root.apply(open)));
    }

    for (title, state) in &nodes {
        let actions = state.legal_actions();
        let key = history_key(state, c.mode);
        let mut share = vec![0.0; actions.len()];
        let mut weight_seen = 0.0;
        let mut rows = Vec::new();
        for class in HandClass::all() {
            let w = class.combo_count() as f64;
            let k = HoldemKey {
                bucket: class.index() as u16,
                betting: key.clone(),
            };
            if let Some(e) = cp.table.get(&k) {
                let p = normalise(&e.strategy_sum);
                for (s, x) in share.iter_mut().zip(&p) {
                    *s += w * x;
                }
                weight_seen += w;
                rows.push((class.name(), p, e.visits));
            }
        }
        println!(
            "== {title} ==  (hands seen: {:.0} of 1326 combos)",
            weight_seen
        );
        for (a, s) in actions.iter().zip(&share) {
            println!(
                "  {:<18} {:5.1}%",
                label(*a),
                100.0 * s / weight_seen.max(1.0)
            );
        }
        if all && title.starts_with("small blind") {
            println!();
            for (name, p, visits) in &rows {
                let cols: Vec<String> = actions
                    .iter()
                    .zip(p)
                    .map(|(a, x)| format!("{} {:4.2}", label(*a), x))
                    .collect();
                println!("  {name:<5} {}   (visits {visits})", cols.join("  "));
            }
        }
        println!();
    }
}

/// Short, CSV-friendly action names (no spaces, no commas).
fn csv_name(a: Action) -> &'static str {
    match a {
        Action::Fold => "fold",
        Action::Check => "check",
        Action::Call => "call",
        Action::Raise {
            size: Size::AllIn, ..
        } => "allin",
        Action::Raise { .. } => "raise",
    }
}

/// One row per hand class at the small blind's first decision: average strategy,
/// average advantage per action (bb) and the gap between the best and the
/// second-best action. See the module docs for why visits / 2 is the number of
/// regret updates at this node.
fn print_root_regrets_csv(cp: &checkpoint::Checkpoint) {
    let c = &cp.config;
    let root = BettingState::new(BettingConfig::heads_up(c.stack_bb));
    let actions = root.legal_actions();
    let key = history_key(&root, c.mode);

    let names: Vec<&str> = actions.iter().map(|a| csv_name(*a)).collect();
    let mut header = vec!["class".to_string(), "combos".into(), "visits".into()];
    header.extend(names.iter().map(|n| format!("p_{n}")));
    header.extend(names.iter().map(|n| format!("adv_{n}")));
    header.extend(["best".to_string(), "second".into(), "gap_bb".into()]);
    println!("{}", header.join(","));

    for class in HandClass::all() {
        let k = HoldemKey {
            bucket: class.index() as u16,
            betting: key.clone(),
        };
        let Some(e) = cp.table.get(&k) else { continue };
        let updates = (e.visits / 2).max(1) as f64;
        let p = normalise(&e.strategy_sum);
        let adv: Vec<f64> = e.regret.iter().map(|r| r / updates).collect();

        // Rank actions by advantage, best first (total order: no NaN here).
        let mut order: Vec<usize> = (0..adv.len()).collect();
        order.sort_by(|&i, &j| adv[j].partial_cmp(&adv[i]).unwrap());
        let (best, second) = (order[0], order[1]);

        let mut row = vec![
            class.name(),
            class.combo_count().to_string(),
            e.visits.to_string(),
        ];
        row.extend(p.iter().map(|x| format!("{x:.4}")));
        row.extend(adv.iter().map(|x| format!("{x:.5}")));
        row.push(names[best].to_string());
        row.push(names[second].to_string());
        row.push(format!("{:.5}", adv[best] - adv[second]));
        println!("{}", row.join(","));
    }
}
