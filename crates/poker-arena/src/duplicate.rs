//! Duplicate heads-up tournaments and round-robin reports.
//!
//! Duplicate: each deal is played twice with the two bots' seats swapped.
//! Both games share the same tournament seed, so they get the same starting
//! button and the same deck for every hand number. A bot that gets the lucky
//! cards in one game has the unlucky ones in the other.

use std::collections::BTreeMap;

use rayon::prelude::*;

use poker_core::Chips;
use poker_core::bot::{Bot, play_tournament};
use poker_core::tournament::{BlindSchedule, LevelAdvance, Speed, Tournament, TournamentConfig};

use crate::contestant::{Contestant, derive_seed};
use crate::error::ArenaError;
use crate::stats::{Z_95, wilson_interval};

/// Everything about a tournament except its seed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TournamentTemplate {
    pub stack: Chips,
    pub schedule: BlindSchedule,
    pub advance: LevelAdvance,
}

impl TournamentTemplate {
    /// The original project's setup: 500 chips each, the classic 15 levels.
    pub fn classic(speed: Speed) -> TournamentTemplate {
        TournamentTemplate {
            stack: 500,
            schedule: BlindSchedule::classic(),
            advance: LevelAdvance::from_speed(speed),
        }
    }

    fn config(&self, seed: u64) -> TournamentConfig {
        TournamentConfig::equal_stacks(2, self.stack, self.schedule.clone(), self.advance, seed)
    }
}

/// Mixed into the tournament seed to make each contestant's private seed.
const SALT_A: u64 = 0xA11C_E000_0000_0001;
const SALT_B: u64 = 0xB0B0_0000_0000_0002;

/// The outcome of one duplicate pair (two games) between contestants A and B.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PairResult {
    pub seed: u64,
    /// Games won by A, out of 2.
    pub a_wins: u8,
    /// Hands played in the game where A sat in seat 0.
    pub hands_a_first: u64,
    /// Hands played in the game where B sat in seat 0.
    pub hands_b_first: u64,
}

/// Plays one heads-up tournament and returns (winning seat, hands played).
fn play_game(
    bots: &mut [Box<dyn Bot>],
    config: TournamentConfig,
) -> Result<(usize, u64), ArenaError> {
    let mut tournament = Tournament::new(config)
        .map_err(|e| ArenaError::Play(poker_core::bot::PlayError::Tournament(e)))?;
    play_tournament(&mut tournament, bots)?;
    let winner = tournament
        .winner()
        .expect("a finished tournament has a winner");
    Ok((winner, tournament.hands_played()))
}

/// Plays one duplicate pair: A in seat 0 first, then B in seat 0 with the same deal.
pub fn duplicate_pair(
    a: &Contestant,
    b: &Contestant,
    template: &TournamentTemplate,
    seed: u64,
) -> Result<PairResult, ArenaError> {
    let seed_a = derive_seed(seed, SALT_A);
    let seed_b = derive_seed(seed, SALT_B);

    let mut bots = vec![a.make(seed_a), b.make(seed_b)];
    let (winner_1, hands_1) = play_game(&mut bots, template.config(seed))?;

    // Same tournament seed (same button, same decks), seats swapped.
    let mut bots = vec![b.make(seed_b), a.make(seed_a)];
    let (winner_2, hands_2) = play_game(&mut bots, template.config(seed))?;

    // A won game 1 if it won from seat 0, and game 2 if it won from seat 1.
    let a_wins = u8::from(winner_1 == 0) + u8::from(winner_2 == 1);
    Ok(PairResult {
        seed,
        a_wins,
        hands_a_first: hands_1,
        hands_b_first: hands_2,
    })
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RoundRobinConfig {
    /// Duplicate pairs per matchup (each pair is two tournaments).
    pub pairs_per_matchup: u64,
    pub template: TournamentTemplate,
    pub master_seed: u64,
}

/// One duplicate pair with the bots' names, for the CSV.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PairRecord {
    pub bot_a: String,
    pub bot_b: String,
    pub result: PairResult,
}

/// The summary of one matchup (A against B).
#[derive(Clone, Debug, PartialEq)]
pub struct Matchup {
    pub bot_a: String,
    pub bot_b: String,
    pub pairs: u64,
    pub games: u64,
    pub a_game_wins: u64,
    pub win_rate: f64,
    pub ci_low: f64,
    pub ci_high: f64,
    pub avg_hands: f64,
}

#[derive(Clone, Debug, PartialEq)]
pub struct RoundRobinReport {
    pub matchups: Vec<Matchup>,
    pub records: Vec<PairRecord>,
}

/// Every contestant plays every other one. Matchups run in parallel across
/// your cores; results are identical on every run because each pair's seed
/// is derived from the master seed, not from thread timing.
pub fn round_robin(
    contestants: &[Contestant],
    config: &RoundRobinConfig,
) -> Result<RoundRobinReport, ArenaError> {
    if contestants.len() < 2 {
        return Err(ArenaError::InvalidConfig(
            "a round robin needs at least two contestants",
        ));
    }
    if config.pairs_per_matchup == 0 {
        return Err(ArenaError::InvalidConfig(
            "pairs_per_matchup must be at least 1",
        ));
    }

    let mut matchups = Vec::new();
    let mut records = Vec::new();
    for i in 0..contestants.len() {
        for j in (i + 1)..contestants.len() {
            let (a, b) = (&contestants[i], &contestants[j]);
            // Each matchup has its own seed stream, so adding a bot to the
            // roster does not change the results of existing matchups.
            let matchup_seed = derive_seed(config.master_seed, ((i as u64) << 32) | j as u64);

            // Parallel over pairs. `collect` into a Result stops at the first
            // error and keeps the results in order.
            let results: Vec<PairResult> = (0..config.pairs_per_matchup)
                .into_par_iter()
                .map(|k| duplicate_pair(a, b, &config.template, derive_seed(matchup_seed, k)))
                .collect::<Result<Vec<_>, ArenaError>>()?;

            let games = 2 * results.len() as u64;
            let a_game_wins: u64 = results.iter().map(|r| r.a_wins as u64).sum();
            let total_hands: u64 = results
                .iter()
                .map(|r| r.hands_a_first + r.hands_b_first)
                .sum();
            let (ci_low, ci_high) = wilson_interval(a_game_wins as f64, games, Z_95);

            matchups.push(Matchup {
                bot_a: a.name().to_string(),
                bot_b: b.name().to_string(),
                pairs: results.len() as u64,
                games,
                a_game_wins,
                win_rate: a_game_wins as f64 / games as f64,
                ci_low,
                ci_high,
                avg_hands: total_hands as f64 / games as f64,
            });
            records.extend(results.into_iter().map(|result| PairRecord {
                bot_a: a.name().to_string(),
                bot_b: b.name().to_string(),
                result,
            }));
        }
    }
    Ok(RoundRobinReport { matchups, records })
}

#[derive(Clone, Debug, PartialEq)]
pub struct Standing {
    pub bot: String,
    pub wins: u64,
    pub games: u64,
    pub win_rate: f64,
}

/// Each bot's share of all duplicate games it played, best first.
pub fn standings(report: &RoundRobinReport) -> Vec<Standing> {
    // (wins, games) per bot. BTreeMap keeps a stable order for equal rates.
    let mut totals: BTreeMap<String, (u64, u64)> = BTreeMap::new();
    for m in &report.matchups {
        let a = totals.entry(m.bot_a.clone()).or_insert((0, 0));
        a.0 += m.a_game_wins;
        a.1 += m.games;
        let b = totals.entry(m.bot_b.clone()).or_insert((0, 0));
        b.0 += m.games - m.a_game_wins;
        b.1 += m.games;
    }
    let mut list: Vec<Standing> = totals
        .into_iter()
        .map(|(bot, (wins, games))| Standing {
            bot,
            wins,
            games,
            win_rate: wins as f64 / games as f64,
        })
        .collect();
    list.sort_by(|x, y| y.win_rate.total_cmp(&x.win_rate));
    list
}

/// A readable text report: every matchup, then the standings.
pub fn format_report(report: &RoundRobinReport) -> String {
    let mut out = String::new();
    out.push_str("Duplicate heads-up tournaments: first bot's win rate, 95% Wilson interval\n");
    for m in &report.matchups {
        out.push_str(&format!(
            "  {:<18} vs {:<18} {:>5.1}%  [{:>5.1}, {:>5.1}]  games {:>5}  avg hands {:>6.1}\n",
            m.bot_a,
            m.bot_b,
            100.0 * m.win_rate,
            100.0 * m.ci_low,
            100.0 * m.ci_high,
            m.games,
            m.avg_hands
        ));
    }
    out.push_str("\nStandings: share of all duplicate games won\n");
    for (rank, s) in standings(report).iter().enumerate() {
        out.push_str(&format!(
            "  {}. {:<18} {:>5.1}%  ({} of {} games)\n",
            rank + 1,
            s.bot,
            100.0 * s.win_rate,
            s.wins,
            s.games
        ));
    }
    out
}

/// One CSV row per duplicate pair, ready for pandas or SQL.
pub fn pairs_csv(report: &RoundRobinReport) -> String {
    let mut out = String::from("bot_a,bot_b,seed,a_wins,hands_a_first,hands_b_first\n");
    for r in &report.records {
        out.push_str(&format!(
            "{},{},{},{},{},{}\n",
            r.bot_a,
            r.bot_b,
            r.result.seed,
            r.result.a_wins,
            r.result.hands_a_first,
            r.result.hands_b_first
        ));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::contestant::baseline_roster;

    fn template() -> TournamentTemplate {
        TournamentTemplate::classic(Speed::Regular)
    }

    fn named<'a>(roster: &'a [Contestant], name: &str) -> &'a Contestant {
        roster
            .iter()
            .find(|c| c.name() == name)
            .expect("bot is in the roster")
    }

    /// Two identical deterministic bots: the second game replays the first
    /// with the seats swapped, so the same seat wins both and the pair is
    /// always exactly one win each. That is the duplicate idea in a nutshell.
    #[test]
    fn identical_bots_split_every_pair() {
        let roster = baseline_roster();
        for name in ["tight-aggressive", "calling-station", "shover"] {
            let bot = named(&roster, name);
            for seed in 0..30 {
                let result = duplicate_pair(bot, bot, &template(), seed).unwrap();
                assert_eq!(result.a_wins, 1, "{name} with seed {seed}");
            }
        }
    }

    #[test]
    fn pair_results_are_reproducible() {
        let roster = baseline_roster();
        let (a, b) = (named(&roster, "random"), named(&roster, "tight-aggressive"));
        for seed in 0..10 {
            assert_eq!(
                duplicate_pair(a, b, &template(), seed).unwrap(),
                duplicate_pair(a, b, &template(), seed).unwrap()
            );
        }
    }

    #[test]
    fn round_robin_is_deterministic_and_complete() {
        let roster = baseline_roster();
        let config = RoundRobinConfig {
            pairs_per_matchup: 20,
            template: template(),
            master_seed: 99,
        };
        let first = round_robin(&roster, &config).unwrap();
        let second = round_robin(&roster, &config).unwrap();
        assert_eq!(first, second, "parallel runs must give identical results");

        assert_eq!(first.matchups.len(), 6); // 4 bots: 4*3/2 matchups
        assert_eq!(first.records.len(), 6 * 20);
        for m in &first.matchups {
            assert_eq!((m.pairs, m.games), (20, 40));
            assert!(m.ci_low <= m.win_rate && m.win_rate <= m.ci_high);
        }
        assert!(first.records.iter().all(|r| r.result.a_wins <= 2));
    }

    #[test]
    fn round_robin_rejects_bad_config() {
        let roster = baseline_roster();
        let config = |pairs| RoundRobinConfig {
            pairs_per_matchup: pairs,
            template: template(),
            master_seed: 1,
        };
        assert!(matches!(
            round_robin(&roster, &config(0)),
            Err(ArenaError::InvalidConfig(_))
        ));
        assert!(matches!(
            round_robin(&roster[..1], &config(5)),
            Err(ArenaError::InvalidConfig(_))
        ));
    }

    #[test]
    fn csv_and_report_format() {
        let roster = baseline_roster();
        let config = RoundRobinConfig {
            pairs_per_matchup: 5,
            template: template(),
            master_seed: 3,
        };
        let report = round_robin(&roster, &config).unwrap();

        let csv = pairs_csv(&report);
        let lines: Vec<&str> = csv.lines().collect();
        assert_eq!(
            lines[0],
            "bot_a,bot_b,seed,a_wins,hands_a_first,hands_b_first"
        );
        assert_eq!(lines.len(), 1 + report.records.len());
        assert!(lines[1..].iter().all(|l| l.split(',').count() == 6));

        let text = format_report(&report);
        for c in &roster {
            assert!(
                text.contains(c.name()),
                "report should mention {}",
                c.name()
            );
        }
        assert!(text.contains("Standings"));
    }

    #[test]
    fn standings_account_for_every_game() {
        let roster = baseline_roster();
        let config = RoundRobinConfig {
            pairs_per_matchup: 10,
            template: template(),
            master_seed: 8,
        };
        let report = round_robin(&roster, &config).unwrap();
        let table = standings(&report);

        // Every game has exactly one winner, so total wins = total games played.
        let total_games: u64 = report.matchups.iter().map(|m| m.games).sum();
        assert_eq!(table.iter().map(|s| s.wins).sum::<u64>(), total_games);
        // Each bot meets the other three: 3 matchups * 20 games.
        assert!(table.iter().all(|s| s.games == 60));
        // Sorted best first.
        assert!(table.windows(2).all(|w| w[0].win_rate >= w[1].win_rate));
    }
}
