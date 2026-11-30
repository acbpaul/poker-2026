//! Prints what a checkpoint learned for the first preflop decisions, to judge
//! the strategy by eye (and to test hypotheses such as "is it tight or loose").
//!
//! cargo run --release -p poker-holdem --bin inspect_preflop -- <checkpoint.bin> [--all]
//!
//! Without --all: only the action frequencies summed over all hands (weighted
//! by how many card combinations each hand class has). With --all: one line
//! per hand class for the small blind's first decision as well.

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
