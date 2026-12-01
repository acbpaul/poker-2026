//! Where in a tournament is an edge won or lost? Plays duplicate heads-up
//! tournaments and records EVERY hand: the effective stack at its start (in
//! big blinds of that level) and the chips the hero won or lost.
//!
//! Why a separate program instead of the arena: the arena only reports who won
//! each tournament. To see whether the 25 bb blueprint loses ground at 12-20 bb
//! we need the result per hand, grouped by depth. Chips are not tournament
//! value, but the per-depth chip result shows WHERE a bot bleeds.
//!
//! Usage (from the workspace root):
//!   cargo run --release -p poker-cfrbot --bin depth_split -- HERO [options]
//! HERO is NAME=CHECKPOINT (a CfrBot, raw policy) or an existing bot name
//! (random, calling-station, shover, tight-aggressive, push-fold, push-fold-30).
//! Options: --pairs N (default 500), --seed S (2026), --data DIR (data),
//!          --threshold T (CfrBot thresholded policy instead of raw),
//!          --opponents a,b,c (default: the six existing bots).
//! Writes depth_split_<hero>.csv: one row per hand.

use std::path::PathBuf;
use std::sync::Arc;

use poker_bots::{CallingStation, PushFoldBot, PushFoldTables, RandomBot, Shover, TightAggressive};
use poker_cfrbot::{Blueprint, CfrBot, CfrStats, Policy};
use poker_core::bot::{Bot, play_hand};
use poker_core::rng::splitmix64;
use poker_core::tournament::{BlindSchedule, LevelAdvance, Speed, Tournament, TournamentConfig};

const EXISTING: [&str; 6] = [
    "random",
    "calling-station",
    "shover",
    "tight-aggressive",
    "push-fold",
    "push-fold-30",
];

/// How to build a fresh bot from a seed.
type Factory = Box<dyn Fn(u64) -> Box<dyn Bot>>;

fn existing(name: &str, tables: &Arc<PushFoldTables>) -> Option<Factory> {
    let t = Arc::clone(tables);
    let f: Factory = match name {
        "random" => Box::new(|s| Box::new(RandomBot::new(s))),
        "calling-station" => Box::new(|_| Box::new(CallingStation)),
        "shover" => Box::new(|_| Box::new(Shover)),
        "tight-aggressive" => Box::new(|_| Box::new(TightAggressive)),
        "push-fold" => Box::new(move |s| Box::new(PushFoldBot::new(Arc::clone(&t), s))),
        "push-fold-30" => {
            Box::new(move |s| Box::new(PushFoldBot::new(Arc::clone(&t), s).with_max_stack(30.0)))
        }
        _ => return None,
    };
    Some(f)
}

/// One hand from the hero's point of view.
struct Row {
    opponent: String,
    pair: u64,
    game: u8,
    hand: u64,
    level: usize,
    big_blind: u64,
    effective_bb: f64,
    hero_button: bool,
    hero_delta_chips: i64,
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let mut pairs = 500u64;
    let mut seed = 2026u64;
    let mut data = PathBuf::from("data");
    let mut threshold: Option<f64> = None;
    let mut opponents: Vec<String> = EXISTING.iter().map(|s| s.to_string()).collect();
    let mut hero_arg: Option<String> = None;
    let mut i = 0;
    while i < args.len() {
        let next = |i: usize| {
            args.get(i + 1)
                .cloned()
                .ok_or(format!("{} needs a value", args[i]))
        };
        match args[i].as_str() {
            "--pairs" => {
                pairs = next(i)?.parse()?;
                i += 1;
            }
            "--seed" => {
                seed = next(i)?.parse()?;
                i += 1;
            }
            "--data" => {
                data = PathBuf::from(next(i)?);
                i += 1;
            }
            "--threshold" => {
                threshold = Some(next(i)?.parse()?);
                i += 1;
            }
            "--opponents" => {
                opponents = next(i)?.split(',').map(str::to_string).collect();
                i += 1;
            }
            other => hero_arg = Some(other.to_string()),
        }
        i += 1;
    }
    let hero_arg = hero_arg.ok_or("give a HERO: NAME=CHECKPOINT or an existing bot name")?;
    let tables = Arc::new(PushFoldTables::load(&data)?);

    let (hero_name, hero): (String, Factory) = match hero_arg.split_once('=') {
        Some((name, path)) => {
            let bp = Arc::new(Blueprint::load(&PathBuf::from(path))?);
            let policy = threshold.map_or(Policy::Raw, Policy::Threshold);
            let t = Arc::clone(&tables);
            let stats = Arc::new(CfrStats::default());
            let n = name.to_string();
            (
                name.to_string(),
                Box::new(move |s| {
                    Box::new(CfrBot::new(
                        &n,
                        Arc::clone(&bp),
                        Arc::clone(&t),
                        policy,
                        Arc::clone(&stats),
                        s,
                    ))
                }),
            )
        }
        None => {
            let f = existing(&hero_arg, &tables).ok_or(format!("unknown bot {hero_arg}"))?;
            (hero_arg.clone(), f)
        }
    };

    let mut rows: Vec<Row> = Vec::new();
    let mut wins: Vec<(String, u64, u64)> = Vec::new();
    for opp_name in &opponents {
        let opp = existing(opp_name, &tables).ok_or(format!("unknown opponent {opp_name}"))?;
        let mut hero_wins = 0u64;
        for pair in 0..pairs {
            let t_seed = splitmix64(seed ^ splitmix64(pair));
            let (seed_h, seed_o) = (splitmix64(t_seed ^ 1), splitmix64(t_seed ^ 2));
            // Duplicate: the same tournament seed twice, hero in seat 0, then seat 1.
            for game in 0..2u8 {
                let hero_seat = game as usize;
                let mut bots: Vec<Box<dyn Bot>> = if hero_seat == 0 {
                    vec![hero(seed_h), opp(seed_o)]
                } else {
                    vec![opp(seed_o), hero(seed_h)]
                };
                let config = TournamentConfig::equal_stacks(
                    2,
                    500,
                    BlindSchedule::classic(),
                    LevelAdvance::from_speed(Speed::Regular),
                    t_seed,
                );
                let mut t = Tournament::new(config)?;
                while !t.is_over() {
                    let before: Vec<u64> = t.stacks().to_vec();
                    let level = t.level();
                    let bb = t.current_blinds().big_blind;
                    let mut hand = t.next_hand()?;
                    let button = hand.button();
                    play_hand(&mut hand, &mut bots)?;
                    let after = hand
                        .result()
                        .expect("play_hand finished the hand")
                        .final_stacks
                        .clone();
                    rows.push(Row {
                        opponent: opp_name.clone(),
                        pair,
                        game,
                        hand: t.hands_played(),
                        level,
                        big_blind: bb,
                        effective_bb: before[0].min(before[1]) as f64 / bb as f64,
                        hero_button: button == hero_seat,
                        hero_delta_chips: after[hero_seat] as i64 - before[hero_seat] as i64,
                    });
                    t.record_hand(&hand)?;
                }
                if t.winner() == Some(hero_seat) {
                    hero_wins += 1;
                }
            }
        }
        println!(
            "{hero_name} vs {opp_name:<17} won {hero_wins} of {} ({:.1}%)",
            2 * pairs,
            100.0 * hero_wins as f64 / (2 * pairs) as f64
        );
        wins.push((opp_name.clone(), hero_wins, 2 * pairs));
    }

    let mut csv = String::from(
        "hero,opponent,pair,game,hand,level,big_blind,effective_bb,hero_button,hero_delta_chips,hero_delta_bb\n",
    );
    for r in &rows {
        csv.push_str(&format!(
            "{hero_name},{},{},{},{},{},{},{:.3},{},{},{:.4}\n",
            r.opponent,
            r.pair,
            r.game,
            r.hand,
            r.level,
            r.big_blind,
            r.effective_bb,
            u8::from(r.hero_button),
            r.hero_delta_chips,
            r.hero_delta_chips as f64 / r.big_blind as f64
        ));
    }
    let file = format!("depth_split_{hero_name}.csv");
    std::fs::write(&file, csv)?;
    println!("wrote {file} ({} hands)", rows.len());
    Ok(())
}
