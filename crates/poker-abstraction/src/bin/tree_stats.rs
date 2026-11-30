//! Prints the size of the abstract betting tree and of the learning problem
//! for several stack depths and history modes, before any training.
//!
//! cargo run --release -p poker-abstraction --bin tree_stats -- [depth_bb ...]

use poker_abstraction::betting::BettingConfig;
use poker_abstraction::tree::analyse;

fn main() {
    let depths: Vec<f64> = {
        let args: Vec<f64> = std::env::args()
            .skip(1)
            .filter_map(|a| a.parse().ok())
            .collect();
        if args.is_empty() {
            vec![5.0, 10.0, 15.0, 25.0, 35.0, 50.0, 100.0]
        } else {
            args
        }
    };
    // Starting bucket counts per street: preflop 169 classes, flop and turn
    // 16 tiers x 4 draw states, river 32 tiers.
    let buckets = [169, 64, 64, 32];
    println!("buckets per street: {buckets:?} (preflop, flop, turn, river)\n");
    for bb in depths {
        let s = analyse(BettingConfig::heads_up(bb), buckets);
        println!(
            "{bb:>6} bb: decision nodes per street {:?}, terminals {}",
            s.decision_nodes, s.terminals
        );
        for (mode, m) in &s.modes {
            println!(
                "          {:<16} keys {:?}  infosets {:>12}  regret slots {:>12}  (inconsistent keys: {})",
                mode.name(),
                m.keys_per_street,
                m.infosets,
                m.slots,
                m.inconsistent_keys
            );
        }
        println!();
    }
}
