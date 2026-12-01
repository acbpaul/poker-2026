//! CfrBot in the arena: 25 bb duplicate cash and 500-chip duplicate tournaments.
//!
//! Usage (from the workspace root, so that `data/` is found):
//!   cargo run --release -p poker-cfrbot --bin arena_cfr -- [options] NAME=CHECKPOINT ...
//! Options:
//!   --pairs N       duplicate tournament pairs per matchup (default 500)
//!   --deals N       duplicate cash deals per matchup (default 5000)
//!   --seed S        master seed (default 2026)
//!   --threshold T   threshold of the second policy variant (default 0.10)
//!   --data DIR      folder with the push/fold tables (default data)
//!   --no-tournaments / --no-cash   skip one format
//!   --no-threshold  only the raw policy (one variant per checkpoint and shallow setting)
//!   --shallow LIST  shallow settings to compare, comma-separated LIMIT:WHO, where
//!                   LIMIT is the push/fold limit in bb and WHO plays the spots the
//!                   push/fold table does not cover: tag (tight-aggressive, the
//!                   original) or bp (the blueprint). Default 10:bp, which is
//!                   CfrBot's default. With more than one setting, names get a
//!                   suffix such as -pf15bp.
//!   --small CKPT    a shallower blueprint (e.g. trained at 15 bb): every variant is
//!                   played both without it and with it (suffix +bNN, NN = its stack)
//!   --switch S      with --small: use it when the effective stack at the start of
//!                   the hand is at or below S bb (default 20)
//!   --small-only    with --small: only the variants that use it
//! Example:
//!   arena_cfr 200M=runs\b25potagg\latest.bin 100M=runs\b25potagg\ckpt_100000800.bin
//!
//! Each checkpoint gives two contestants: NAME (raw average strategy) and
//! NAME-tXX (thresholded at XX%). Matchups:
//!   - every variant against the six existing bots;
//!   - every pair of variants (raw vs thresholded, early vs late checkpoints);
//!   - every variant against a copy of itself (self-play: should be about 50%
//!     and about 0 bb/100; mainly a bug detector).
//!
//! Every matchup uses the same master seed, so all matchups see the same
//! tournaments and the same cash deals (common random numbers: differences
//! between opponents are not blurred by different card luck).
//!
//! Writes arena_cfr_tournaments.csv, arena_cfr_cash.csv, arena_cfr_stats.csv and
//! arena_cfr_pairs.csv (one row per duplicate tournament pair; every matchup uses
//! the same pair seeds, so two variants can be compared PAIR BY PAIR against the
//! same opponent, which is much more precise than comparing their two intervals)
//! (the CfrBot counters per matchup and format, e.g. how often a hand became
//! "detached").

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Instant;

use poker_arena::{
    CashConfig, CashResult, Contestant, Matchup, RoundRobinConfig, TournamentTemplate, cash_csv,
    cash_duplicate, roster_with_push_fold, round_robin,
};
use poker_bots::PushFoldTables;
use poker_cfrbot::bot::StatsSnapshot;
use poker_cfrbot::{Blueprint, CfrBot, CfrStats, Policy, Uncovered};
use poker_core::bot::Bot;
use poker_core::tournament::Speed;

struct Options {
    pairs: u64,
    deals: u64,
    seed: u64,
    threshold: f64,
    data: PathBuf,
    tournaments: bool,
    cash: bool,
    threshold_variant: bool,
    shallow: Vec<(f64, Uncovered)>,
    small: Option<PathBuf>,
    switch_bb: f64,
    small_only: bool,
    checkpoints: Vec<(String, PathBuf)>,
}

fn parse_args() -> Result<Options, String> {
    let mut o = Options {
        pairs: 500,
        deals: 5000,
        seed: 2026,
        threshold: 0.10,
        data: PathBuf::from("data"),
        tournaments: true,
        cash: true,
        threshold_variant: true,
        shallow: vec![(10.0, Uncovered::Blueprint)],
        small: None,
        switch_bb: 20.0,
        small_only: false,
        checkpoints: Vec::new(),
    };
    let args: Vec<String> = std::env::args().skip(1).collect();
    let mut i = 0;
    let value = |i: usize| -> Result<&String, String> {
        args.get(i + 1)
            .ok_or_else(|| format!("{} needs a value", args[i]))
    };
    while i < args.len() {
        let a = &args[i];
        let number = |v: &String| v.parse::<u64>().map_err(|e| format!("{a}: {e}"));
        match a.as_str() {
            "--pairs" => {
                o.pairs = number(value(i)?)?;
                i += 1;
            }
            "--deals" => {
                o.deals = number(value(i)?)?;
                i += 1;
            }
            "--seed" => {
                o.seed = number(value(i)?)?;
                i += 1;
            }
            "--threshold" => {
                o.threshold = value(i)?.parse().map_err(|e| format!("{a}: {e}"))?;
                i += 1;
            }
            "--data" => {
                o.data = PathBuf::from(value(i)?);
                i += 1;
            }
            "--no-tournaments" => o.tournaments = false,
            "--no-cash" => o.cash = false,
            "--no-threshold" => o.threshold_variant = false,
            "--small-only" => o.small_only = true,
            "--small" => {
                o.small = Some(PathBuf::from(value(i)?));
                i += 1;
            }
            "--switch" => {
                o.switch_bb = value(i)?.parse().map_err(|e| format!("{a}: {e}"))?;
                i += 1;
            }
            "--shallow" => {
                o.shallow = value(i)?
                    .split(',')
                    .map(parse_shallow)
                    .collect::<Result<_, _>>()?;
                i += 1;
            }
            _ => {
                let (name, path) = a
                    .split_once('=')
                    .ok_or_else(|| format!("expected NAME=CHECKPOINT, got {a}"))?;
                o.checkpoints.push((name.to_string(), PathBuf::from(path)));
            }
        }
        i += 1;
    }
    if o.checkpoints.is_empty() {
        return Err("give at least one NAME=CHECKPOINT".into());
    }
    Ok(o)
}

/// "15:bp" -> (15.0, Blueprint).
fn parse_shallow(spec: &str) -> Result<(f64, Uncovered), String> {
    let (limit, who) = spec
        .split_once(':')
        .ok_or(format!("--shallow expects LIMIT:WHO, got {spec}"))?;
    let limit: f64 = limit.parse().map_err(|e| format!("{spec}: {e}"))?;
    let who = match who {
        "tag" => Uncovered::TightAggressive,
        "bp" => Uncovered::Blueprint,
        _ => return Err(format!("{spec}: WHO must be tag or bp")),
    };
    if !(0.0..=20.0).contains(&limit) {
        return Err(format!("{spec}: the push/fold table covers 0-20 bb"));
    }
    Ok((limit, who))
}

/// One CfrBot contestant recipe: blueprint + policy + display name.
#[derive(Clone)]
struct Variant {
    name: String,
    blueprint: Arc<Blueprint>,
    policy: Policy,
    shallow: (f64, Uncovered),
    small: Option<(Arc<Blueprint>, f64)>,
}

impl Variant {
    /// A contestant whose bots all report into `stats`.
    fn contestant(
        &self,
        name: &str,
        tables: &Arc<PushFoldTables>,
        stats: &Arc<CfrStats>,
    ) -> Contestant {
        let (blueprint, tables, stats) = (
            Arc::clone(&self.blueprint),
            Arc::clone(tables),
            Arc::clone(stats),
        );
        let (policy, bot_name, shallow) = (self.policy, name.to_string(), self.shallow);
        let small = self.small.clone();
        Contestant::new(name, move |seed| -> Box<dyn Bot> {
            let bot = CfrBot::new(
                &bot_name,
                Arc::clone(&blueprint),
                Arc::clone(&tables),
                policy,
                Arc::clone(&stats),
                seed,
            )
            .with_shallow(shallow.0, shallow.1);
            match &small {
                Some((bp, switch)) => Box::new(bot.with_small_blueprint(Arc::clone(bp), *switch)),
                None => Box::new(bot),
            }
        })
    }
}

/// The opponent of a matchup.
enum Opponent {
    /// Index into the existing roster (random, calling-station, ...).
    Existing(usize),
    /// Another CfrBot variant (or a copy of the same one for self-play).
    Cfr(Variant, String),
}

struct StatsRow {
    format: &'static str,
    bot: String,
    opponent: String,
    s: StatsSnapshot,
}

fn stats_csv(rows: &[StatsRow]) -> String {
    let mut out = String::from(
        "format,bot,opponent,hands,decisions,shallow_hands,small_blueprint_hands,detached_hands,detached_rate,detached_decisions,unseen_infosets,forced_all_in\n",
    );
    for r in rows {
        let s = r.s;
        let rate = s.detached_hands as f64 / s.hands.max(1) as f64;
        out.push_str(&format!(
            "{},{},{},{},{},{},{},{},{:.5},{},{},{}\n",
            r.format,
            r.bot,
            r.opponent,
            s.hands,
            s.decisions,
            s.shallow_hands,
            s.small_blueprint_hands,
            s.detached_hands,
            rate,
            s.detached_decisions,
            s.unseen_infosets,
            s.forced_all_in
        ));
    }
    out
}

fn tournaments_csv(rows: &[Matchup]) -> String {
    let mut out =
        String::from("bot_a,bot_b,pairs,games,a_game_wins,win_rate,ci_low,ci_high,avg_hands\n");
    for m in rows {
        out.push_str(&format!(
            "{},{},{},{},{},{:.4},{:.4},{:.4},{:.2}\n",
            m.bot_a,
            m.bot_b,
            m.pairs,
            m.games,
            m.a_game_wins,
            m.win_rate,
            m.ci_low,
            m.ci_high,
            m.avg_hands
        ));
    }
    out
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let o = parse_args().map_err(|e| format!("{e}\n(see the usage at the top of arena_cfr.rs)"))?;
    let tables = Arc::new(PushFoldTables::load(&o.data)?);

    let small_bp: Option<Arc<Blueprint>> = match &o.small {
        Some(path) => {
            let bp = Blueprint::load(path)?;
            println!(
                "small blueprint: {} ({} iterations, {} infosets, {} bb), used at or below {} bb",
                path.display(),
                bp.iterations(),
                bp.len(),
                bp.stack_bb(),
                o.switch_bb
            );
            Some(Arc::new(bp))
        }
        None => None,
    };
    if o.small_only && small_bp.is_none() {
        return Err("--small-only needs --small".into());
    }

    // Variants per checkpoint: policies x shallow settings x (with/without small).
    let mut variants = Vec::new();
    for (name, path) in &o.checkpoints {
        let blueprint = Arc::new(Blueprint::load(Path::new(path))?);
        println!(
            "{name}: {} ({} iterations, {} infosets, {} bb, {})",
            path.display(),
            blueprint.iterations(),
            blueprint.len(),
            blueprint.stack_bb(),
            blueprint.mode().name()
        );
        assert_eq!(
            blueprint.stack_bb(),
            25.0,
            "arena_cfr tests 25 bb blueprints"
        );
        let mut policies = vec![(name.clone(), Policy::Raw)];
        if o.threshold_variant {
            policies.push((
                format!("{name}-t{:02}", (o.threshold * 100.0).round() as u32),
                Policy::Threshold(o.threshold),
            ));
        }
        for (base, policy) in policies {
            for &shallow in &o.shallow {
                let suffix = if o.shallow.len() > 1 {
                    let who = match shallow.1 {
                        Uncovered::TightAggressive => "tag",
                        Uncovered::Blueprint => "bp",
                    };
                    format!("-pf{}{who}", shallow.0)
                } else {
                    String::new()
                };
                if !o.small_only {
                    variants.push(Variant {
                        name: format!("{base}{suffix}"),
                        blueprint: Arc::clone(&blueprint),
                        policy,
                        shallow,
                        small: None,
                    });
                }
                if let Some(small) = &small_bp {
                    variants.push(Variant {
                        name: format!("{base}{suffix}+b{}", small.stack_bb()),
                        blueprint: Arc::clone(&blueprint),
                        policy,
                        shallow,
                        small: Some((Arc::clone(small), o.switch_bb)),
                    });
                }
            }
        }
    }

    let existing_names: Vec<String> = roster_with_push_fold(&o.data)?
        .iter()
        .map(|c| c.name().to_string())
        .collect();

    // Matchup list: (A, B).
    let mut matchups: Vec<(Variant, Opponent)> = Vec::new();
    for v in &variants {
        for k in 0..existing_names.len() {
            matchups.push((v.clone(), Opponent::Existing(k)));
        }
    }
    for (i, a) in variants.iter().enumerate() {
        for b in &variants[i + 1..] {
            matchups.push((a.clone(), Opponent::Cfr(b.clone(), b.name.clone())));
        }
    }
    for v in &variants {
        matchups.push((
            v.clone(),
            Opponent::Cfr(v.clone(), format!("{}-copy", v.name)),
        ));
    }
    println!(
        "{} matchups; {} tournament pairs and {} cash deals each; seed {}\n",
        matchups.len(),
        if o.tournaments { o.pairs } else { 0 },
        if o.cash { o.deals } else { 0 },
        o.seed
    );

    let mut tour_rows: Vec<Matchup> = Vec::new();
    let mut pair_rows = String::from("bot_a,bot_b,pair,seed,a_wins,hands_a_first,hands_b_first\n");
    let mut cash_rows: Vec<CashResult> = Vec::new();
    let mut stats_rows: Vec<StatsRow> = Vec::new();
    let started = Instant::now();

    for (a, b) in &matchups {
        for format in ["tournament", "cash"] {
            if (format == "tournament" && !o.tournaments) || (format == "cash" && !o.cash) {
                continue;
            }
            // Fresh counters per matchup and format, so rates can be compared.
            let stats_a = Arc::new(CfrStats::default());
            let stats_b = Arc::new(CfrStats::default());
            let contestant_a = a.contestant(&a.name, &tables, &stats_a);
            let (contestant_b, b_is_cfr) = match b {
                Opponent::Existing(k) => (roster_with_push_fold(&o.data)?.swap_remove(*k), false),
                Opponent::Cfr(v, name) => (v.contestant(name, &tables, &stats_b), true),
            };
            let b_name = contestant_b.name().to_string();
            let t0 = Instant::now();
            if format == "tournament" {
                let mut template = TournamentTemplate::classic(Speed::Regular);
                template.stack = 500;
                let report = round_robin(
                    &[contestant_a, contestant_b],
                    &RoundRobinConfig {
                        pairs_per_matchup: o.pairs,
                        template,
                        master_seed: o.seed,
                    },
                )?;
                let m = report.matchups[0].clone();
                for (k, rec) in report.records.iter().enumerate() {
                    let r = &rec.result;
                    pair_rows.push_str(&format!(
                        "{},{},{k},{},{},{},{}\n",
                        rec.bot_a, rec.bot_b, r.seed, r.a_wins, r.hands_a_first, r.hands_b_first
                    ));
                }
                println!(
                    "tournament  {:<14} vs {:<18} {:5.1}% [{:4.1}, {:4.1}]  ({:.0} hands/game, {:.1}s)",
                    m.bot_a,
                    m.bot_b,
                    100.0 * m.win_rate,
                    100.0 * m.ci_low,
                    100.0 * m.ci_high,
                    m.avg_hands,
                    t0.elapsed().as_secs_f64()
                );
                tour_rows.push(m);
            } else {
                let mut config = CashConfig::new(o.deals, o.seed);
                config.stack_bb = 25;
                let r = cash_duplicate(&contestant_a, &contestant_b, &config)?;
                println!(
                    "cash 25 bb  {:<14} vs {:<18} {:+7.1} +- {:5.1} bb/100  ({:.1}s)",
                    r.bot_a,
                    r.bot_b,
                    r.bb_per_100,
                    2.0 * r.std_error,
                    t0.elapsed().as_secs_f64()
                );
                cash_rows.push(r);
            }
            stats_rows.push(StatsRow {
                format,
                bot: a.name.clone(),
                opponent: b_name.clone(),
                s: stats_a.snapshot(),
            });
            if b_is_cfr {
                stats_rows.push(StatsRow {
                    format,
                    bot: b_name,
                    opponent: a.name.clone(),
                    s: stats_b.snapshot(),
                });
            }
        }
    }

    std::fs::write("arena_cfr_tournaments.csv", tournaments_csv(&tour_rows))?;
    std::fs::write("arena_cfr_cash.csv", cash_csv(&cash_rows))?;
    std::fs::write("arena_cfr_stats.csv", stats_csv(&stats_rows))?;
    std::fs::write("arena_cfr_pairs.csv", pair_rows)?;
    println!(
        "\n(+- is two standard errors; [..] is the 95% Wilson interval)\nwrote arena_cfr_tournaments.csv, arena_cfr_cash.csv, arena_cfr_stats.csv, arena_cfr_pairs.csv in {:.0}s",
        started.elapsed().as_secs_f64()
    );
    Ok(())
}
