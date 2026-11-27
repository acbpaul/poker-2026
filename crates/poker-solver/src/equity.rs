//! Preflop all-in equities between the 169 starting-hand classes, computed
//! exactly (every possible board) and cached in a small file.
//!
//! Equity here means: probability that hand A wins the showdown, counting a
//! tie as half a win.

use std::collections::HashMap;
use std::fmt;
use std::io::Write;
use std::path::Path;

use rayon::prelude::*;

use poker_core::card::Card;
use poker_core::fast;

use crate::classes::{CLASS_COUNT, HandClass};
use crate::symmetry::{Orbit, key_to_hands, suit_permutations, swapped_key};

// ---------------------------------------------------------------------------
// Exact equity of one matchup
// ---------------------------------------------------------------------------

/// 2 if `hero` beats `villain`, 1 on a tie, 0 if it loses (so scores are in half-wins).
fn compare(hero: &[Card; 7], villain: &[Card; 7]) -> u64 {
    match fast::evaluate(hero).cmp(&fast::evaluate(villain)) {
        std::cmp::Ordering::Greater => 2,
        std::cmp::Ordering::Equal => 1,
        std::cmp::Ordering::Less => 0,
    }
}

/// Exact equity of `h1` against `h2` when `board` (0 to 5 cards) is already
/// dealt: every way to complete the board is enumerated.
/// With an empty board that is all C(48,5) = 1,712,304 boards.
///
/// Precondition: all cards are distinct (not checked).
pub fn equity_with_board(h1: [Card; 2], h2: [Card; 2], board: &[Card]) -> f64 {
    assert!(board.len() <= 5, "a board has at most 5 cards");
    let rest: Vec<Card> = Card::all()
        .filter(|c| !h1.contains(c) && !h2.contains(c) && !board.contains(c))
        .collect();
    let need = 5 - board.len();
    let n = rest.len();

    // The seven cards of each player: two hole cards, then the five board cards.
    let mut hero = [h1[0]; 7];
    let mut villain = [h2[0]; 7];
    hero[1] = h1[1];
    villain[1] = h2[1];
    for (i, &card) in board.iter().enumerate() {
        hero[2 + i] = card;
        villain[2 + i] = card;
    }
    let first_free = 2 + board.len();

    let mut score = 0u64;
    let mut total = 0u64;
    if need == 0 {
        score = compare(&hero, &villain);
        total = 1;
    } else {
        // Walk through every combination of `need` cards out of `rest`
        // (the same stepping scheme as the test helper in poker-core).
        let mut idx = [0usize; 5];
        for (i, slot) in idx.iter_mut().enumerate().take(need) {
            *slot = i;
        }
        'boards: loop {
            for i in 0..need {
                let card = rest[idx[i]];
                hero[first_free + i] = card;
                villain[first_free + i] = card;
            }
            score += compare(&hero, &villain);
            total += 1;

            // Step to the next combination: find the rightmost index that can grow.
            let mut pos = need;
            loop {
                if pos == 0 {
                    break 'boards;
                }
                pos -= 1;
                if idx[pos] != pos + n - need {
                    break;
                }
            }
            idx[pos] += 1;
            for j in (pos + 1)..need {
                idx[j] = idx[j - 1] + 1;
            }
        }
    }
    score as f64 / (2.0 * total as f64)
}

/// The preflop equity of the first hand of an orbit key against the second.
/// This is the expensive function: about 1.7 million boards.
pub fn exact_orbit_equity(key: [u8; 4]) -> f64 {
    let (h1, h2) = key_to_hands(key);
    equity_with_board(h1, h2, &[])
}

// ---------------------------------------------------------------------------
// The table and its file format
// ---------------------------------------------------------------------------

const MAGIC: &[u8; 8] = b"POKEQ169";
const VERSION: u32 = 1;
const HEADER_LEN: usize = 12;

#[derive(Debug)]
pub enum EquityError {
    Io(std::io::Error),
    BadFormat(&'static str),
}

impl From<std::io::Error> for EquityError {
    fn from(error: std::io::Error) -> EquityError {
        EquityError::Io(error)
    }
}

impl fmt::Display for EquityError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            EquityError::Io(e) => write!(f, "I/O error: {e}"),
            EquityError::BadFormat(why) => write!(f, "bad equity file: {why}"),
        }
    }
}

impl std::error::Error for EquityError {}

/// `equity(a, b)` for all 169 x 169 pairs of hand classes: the average, over
/// every pair of specific hands (one from each class, no shared cards), of
/// the exact all-in equity. Entries that were never computed are NaN (never
/// the case in a finished table).
#[derive(Clone, Debug)]
pub struct EquityTable {
    values: Vec<f64>,
}

impl EquityTable {
    /// Equity of class `a` against class `b`.
    pub fn get(&self, a: HandClass, b: HandClass) -> f64 {
        self.values[a.index() * CLASS_COUNT + b.index()]
    }

    /// File contents: magic, version, then 169*169 little-endian f64 values.
    pub fn to_bytes(&self) -> Vec<u8> {
        let mut out = Vec::with_capacity(HEADER_LEN + self.values.len() * 8);
        out.extend_from_slice(MAGIC);
        out.extend_from_slice(&VERSION.to_le_bytes());
        for value in &self.values {
            out.extend_from_slice(&value.to_le_bytes());
        }
        out
    }

    pub fn from_bytes(bytes: &[u8]) -> Result<EquityTable, EquityError> {
        if bytes.len() != HEADER_LEN + CLASS_COUNT * CLASS_COUNT * 8 {
            return Err(EquityError::BadFormat("wrong file size"));
        }
        if &bytes[..8] != MAGIC {
            return Err(EquityError::BadFormat("wrong magic number"));
        }
        let version = u32::from_le_bytes(bytes[8..12].try_into().expect("4 bytes"));
        if version != VERSION {
            return Err(EquityError::BadFormat("unsupported version"));
        }
        let values = bytes[HEADER_LEN..]
            .chunks_exact(8)
            .map(|chunk| f64::from_le_bytes(chunk.try_into().expect("chunks are 8 bytes")))
            .collect();
        Ok(EquityTable { values })
    }

    pub fn save(&self, path: &Path) -> Result<(), EquityError> {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        std::fs::write(path, self.to_bytes())?;
        Ok(())
    }

    pub fn load(path: &Path) -> Result<EquityTable, EquityError> {
        EquityTable::from_bytes(&std::fs::read(path)?)
    }

    /// One row per class pair, for analysis in pandas or SQL.
    pub fn to_csv(&self) -> String {
        let mut out = String::from("hand_a,hand_b,equity\n");
        for a in HandClass::all() {
            for b in HandClass::all() {
                out.push_str(&format!("{},{},{:.9}\n", a, b, self.get(a, b)));
            }
        }
        out
    }
}

// ---------------------------------------------------------------------------
// Building the table
// ---------------------------------------------------------------------------

/// Combines per-orbit equities into the class table.
///
/// For every orbit (a group of equivalent ordered matchups) we know the
/// hero's equity `w`: computed directly if the key is smaller than its mirror,
/// exactly 0.5 if it is its own mirror, and 1 - (mirror's equity) otherwise.
/// Each class pair's equity is the size-weighted average of its orbits.
fn table_from_equities(
    orbits: &[Orbit],
    computed: &HashMap<[u8; 4], f64>,
    perms: &[[u8; 4]],
) -> EquityTable {
    let cells = CLASS_COUNT * CLASS_COUNT;
    let mut numerator = vec![0.0f64; cells];
    let mut denominator = vec![0.0f64; cells];

    for orbit in orbits {
        let mirror = swapped_key(orbit.key, perms);
        let w = if orbit.key < mirror {
            *computed
                .get(&orbit.key)
                .expect("every key below its mirror was computed")
        } else if orbit.key == mirror {
            0.5 // the matchup is its own mirror image: a perfectly even split
        } else {
            1.0 - *computed
                .get(&mirror)
                .expect("every key below its mirror was computed")
        };
        let (h1, h2) = key_to_hands(orbit.key);
        let cell =
            HandClass::from_cards(h1).index() * CLASS_COUNT + HandClass::from_cards(h2).index();
        numerator[cell] += orbit.size as f64 * w;
        denominator[cell] += orbit.size as f64;
    }

    let values = numerator
        .iter()
        .zip(&denominator)
        .map(|(n, d)| if *d > 0.0 { n / d } else { f64::NAN })
        .collect();
    EquityTable { values }
}

/// Reads saved results; repairs a torn last record (from an interrupted run).
fn load_checkpoint(path: &Path) -> Result<HashMap<[u8; 4], f64>, EquityError> {
    let Ok(bytes) = std::fs::read(path) else {
        return Ok(HashMap::new()); // no checkpoint yet
    };
    let valid_len = bytes.len() / 12 * 12;
    if valid_len != bytes.len() {
        // Cut the incomplete record off, so new records line up again.
        let file = std::fs::OpenOptions::new().write(true).open(path)?;
        file.set_len(valid_len as u64)?;
    }
    Ok(bytes[..valid_len]
        .chunks_exact(12)
        .map(|record| {
            let key = [record[0], record[1], record[2], record[3]];
            let w = f64::from_le_bytes(record[4..12].try_into().expect("8 bytes"));
            (key, w)
        })
        .collect())
}

/// Appends results to the checkpoint: 12 bytes each (4 key bytes + one f64).
fn append_checkpoint(path: &Path, results: &[([u8; 4], f64)]) -> Result<(), EquityError> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let mut file = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(path)?;
    let mut buffer = Vec::with_capacity(results.len() * 12);
    for (key, w) in results {
        buffer.extend_from_slice(key);
        buffer.extend_from_slice(&w.to_le_bytes());
    }
    file.write_all(&buffer)?;
    Ok(())
}

/// Progress report after each chunk of work.
#[derive(Clone, Copy, Debug)]
pub struct Progress {
    /// Matchups finished (including ones loaded from the checkpoint).
    pub done: usize,
    pub total: usize,
    /// How many of `done` came from the checkpoint rather than this run.
    pub resumed: usize,
}

/// Builds the class table from orbits, computing each needed orbit with
/// `compute` (in parallel, in chunks) and optionally saving a checkpoint
/// after every chunk, so an interrupted run resumes where it stopped.
///
/// `compute` is a parameter so tests can use a cheap fake; the real program
/// passes `exact_orbit_equity`.
pub fn build_table_with(
    orbits: &[Orbit],
    compute: impl Fn([u8; 4]) -> f64 + Sync,
    checkpoint: Option<&Path>,
    chunk_size: usize,
    mut report: impl FnMut(Progress),
) -> Result<EquityTable, EquityError> {
    let perms = suit_permutations();

    // Only keys below their mirror need computing (sorted, because `orbits` is).
    let to_compute: Vec<[u8; 4]> = orbits
        .iter()
        .map(|o| o.key)
        .filter(|&key| key < swapped_key(key, &perms))
        .collect();

    let mut computed = match checkpoint {
        Some(path) => load_checkpoint(path)?,
        None => HashMap::new(),
    };
    // Ignore checkpoint entries that do not belong to this job.
    computed.retain(|key, _| to_compute.binary_search(key).is_ok());
    let resumed = computed.len();

    let pending: Vec<[u8; 4]> = to_compute
        .iter()
        .copied()
        .filter(|key| !computed.contains_key(key))
        .collect();

    for chunk in pending.chunks(chunk_size.max(1)) {
        // Parallel over the chunk; the results come back in order.
        let results: Vec<([u8; 4], f64)> =
            chunk.par_iter().map(|&key| (key, compute(key))).collect();
        if let Some(path) = checkpoint {
            append_checkpoint(path, &results)?;
        }
        computed.extend(results);
        report(Progress {
            done: computed.len(),
            total: to_compute.len(),
            resumed,
        });
    }

    Ok(table_from_equities(orbits, &computed, &perms))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::symmetry::{all_hands, orbits_of};
    use poker_core::card::parse_cards;
    use std::sync::atomic::{AtomicUsize, Ordering};

    fn hand(text: &str) -> [Card; 2] {
        let cards = parse_cards(text).unwrap();
        [cards[0], cards[1]]
    }

    fn board(text: &str) -> Vec<Card> {
        parse_cards(text).unwrap()
    }

    /// Exact values computed independently in Python (different evaluator,
    /// brute-force enumeration of every runout).
    #[test]
    fn partial_boards_match_python_exactly() {
        let cases = [
            // aces vs kings on a dry flop: 907 of 990 runouts' worth of equity
            ("As Ah", "Ks Kh", "2c 7d 9h", 907.0 / 990.0),
            // nut flush draw plus overcards vs a pair of queens on a flop
            ("Ah Kh", "Qs Qd", "Th 7h 2c", 49.0 / 90.0),
            // the same hands on the turn: 44 possible rivers
            ("Ah Kh", "Qs Qd", "Th 7h 2c 3d", 15.0 / 44.0),
        ];
        for (a, b, flop, expected) in cases {
            let got = equity_with_board(hand(a), hand(b), &board(flop));
            assert!(
                (got - expected).abs() < 1e-12,
                "{a} vs {b} on {flop}: {got} vs {expected}"
            );
        }
    }

    #[test]
    fn complete_boards_are_decided() {
        let full = board("2c 7d 9h Js 3c");
        assert_eq!(equity_with_board(hand("As Ad"), hand("Ks Kd"), &full), 1.0);
        assert_eq!(equity_with_board(hand("Ks Kd"), hand("As Ad"), &full), 0.0);
        // Both players play the royal flush on the board: an exact tie.
        let royal = board("As Ks Qs Js Ts");
        assert_eq!(equity_with_board(hand("2c 3d"), hand("2d 3c"), &royal), 0.5);
    }

    #[test]
    fn swapping_the_hands_gives_the_complement() {
        let flop = board("Th 7h 2c");
        let a = equity_with_board(hand("Ah Kh"), hand("Qs Qd"), &flop);
        let b = equity_with_board(hand("Qs Qd"), hand("Ah Kh"), &flop);
        assert!((a + b - 1.0).abs() < 1e-12);
    }

    #[test]
    fn file_format_round_trips_and_is_validated() {
        let table = EquityTable {
            values: (0..CLASS_COUNT * CLASS_COUNT)
                .map(|i| i as f64 / 1000.0)
                .collect(),
        };
        let bytes = table.to_bytes();
        assert_eq!(bytes.len(), 12 + 169 * 169 * 8);
        let back = EquityTable::from_bytes(&bytes).unwrap();
        assert_eq!(back.values, table.values);

        let mut bad_magic = bytes.clone();
        bad_magic[0] = b'X';
        assert!(matches!(
            EquityTable::from_bytes(&bad_magic),
            Err(EquityError::BadFormat(_))
        ));
        let mut bad_version = bytes.clone();
        bad_version[8] = 99;
        assert!(matches!(
            EquityTable::from_bytes(&bad_version),
            Err(EquityError::BadFormat(_))
        ));
        assert!(matches!(
            EquityTable::from_bytes(&bytes[..100]),
            Err(EquityError::BadFormat(_))
        ));
    }

    /// A cheap, deterministic stand-in for the real equity computation.
    fn fake(key: [u8; 4]) -> f64 {
        (key.iter().map(|&b| b as u32).sum::<u32>() % 100) as f64 / 100.0
    }

    fn ace_king_orbits() -> Vec<Orbit> {
        let cards: Vec<Card> = Card::all().filter(|c| c.rank() >= 11).collect();
        let mut hands = Vec::new();
        for i in 0..cards.len() {
            for j in (i + 1)..cards.len() {
                hands.push([cards[i], cards[j]]);
            }
        }
        orbits_of(&hands)
    }

    /// Whatever the matchup equities are, the assembled table must be a
    /// consistent "A vs B / B vs A" table: complementary entries and 0.5 on the diagonal.
    #[test]
    fn assembly_is_symmetric_for_any_matchup_function() {
        let orbits = ace_king_orbits();
        let table = build_table_with(&orbits, fake, None, 4, |_| {}).unwrap();

        let names = ["AA", "KK", "AKs", "AKo"];
        for a in names {
            let a = HandClass::from_name(a).unwrap();
            assert!((table.get(a, a) - 0.5).abs() < 1e-12, "{a} vs itself");
            for b in names {
                let b = HandClass::from_name(b).unwrap();
                let sum = table.get(a, b) + table.get(b, a);
                assert!((sum - 1.0).abs() < 1e-12, "{a} vs {b}");
            }
        }
        // Class pairs that never occur in this universe stay NaN ("not computed").
        let (low, other) = (
            HandClass::from_name("22").unwrap(),
            HandClass::from_name("33").unwrap(),
        );
        assert!(table.get(low, other).is_nan());
    }

    #[test]
    fn resuming_from_a_checkpoint_gives_identical_results() {
        let orbits = ace_king_orbits();
        let perms = suit_permutations();
        let keys: Vec<[u8; 4]> = orbits
            .iter()
            .map(|o| o.key)
            .filter(|&k| k < swapped_key(k, &perms))
            .collect();
        let fresh = build_table_with(&orbits, fake, None, 3, |_| {}).unwrap();

        // Pretend a previous run finished the first half, then died mid-write.
        let path =
            std::env::temp_dir().join(format!("poker_equity_test_{}.partial", std::process::id()));
        let _ = std::fs::remove_file(&path);
        let half = keys.len() / 2;
        let finished: Vec<([u8; 4], f64)> = keys[..half].iter().map(|&k| (k, fake(k))).collect();
        append_checkpoint(&path, &finished).unwrap();
        let mut file = std::fs::OpenOptions::new()
            .append(true)
            .open(&path)
            .unwrap();
        file.write_all(&[1, 2, 3, 4, 5]).unwrap(); // a torn record
        drop(file);

        let calls = AtomicUsize::new(0);
        let counted = |key: [u8; 4]| {
            calls.fetch_add(1, Ordering::SeqCst);
            fake(key)
        };
        let mut last_progress = None;
        let resumed = build_table_with(&orbits, counted, Some(&path), 2, |p| {
            last_progress = Some(p)
        })
        .unwrap();

        // Only the unfinished half was computed, and the result is identical.
        assert_eq!(calls.load(Ordering::SeqCst), keys.len() - half);
        assert_eq!(resumed.to_bytes(), fresh.to_bytes());
        let progress = last_progress.expect("at least one chunk ran");
        assert_eq!(
            (progress.done, progress.total, progress.resumed),
            (keys.len(), keys.len(), half)
        );
        // The torn record was cut off, so the file is made of whole records again.
        assert_eq!(std::fs::metadata(&path).unwrap().len() % 12, 0);
        let _ = std::fs::remove_file(&path);
    }

    /// Checks the full preflop enumeration against Monte Carlo estimates made
    /// independently in Python (150,000 boards each, standard error about 0.001).
    #[test]
    #[ignore = "slow in debug; run with: cargo test --release -p poker-solver -- --ignored"]
    fn exact_preflop_matchups_match_monte_carlo() {
        let aces_kings = equity_with_board(hand("As Ah"), hand("Ks Kh"), &[]);
        assert!(
            (aces_kings - 0.82489).abs() < 0.004,
            "AsAh vs KsKh: {aces_kings}"
        );
        let big_slick = equity_with_board(hand("As Ks"), hand("Qh Qd"), &[]);
        assert!(
            (big_slick - 0.46113).abs() < 0.005,
            "AsKs vs QhQd: {big_slick}"
        );
    }

    /// Run after building the table (cargo run --release -p poker-solver --bin build_equity).
    #[test]
    #[ignore = "needs data/equity169.bin; run after building it"]
    fn built_table_passes_integrity_checks() {
        let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../data/equity169.bin");
        let table = EquityTable::load(&path).expect("build the table first");

        // How many pairs of non-overlapping hands each class pair has (the weights).
        let hands = all_hands();
        let mut weight = vec![0.0f64; CLASS_COUNT * CLASS_COUNT];
        for &h1 in &hands {
            for &h2 in &hands {
                if h1[0] == h2[0] || h1[0] == h2[1] || h1[1] == h2[0] || h1[1] == h2[1] {
                    continue;
                }
                let cell = HandClass::from_cards(h1).index() * CLASS_COUNT
                    + HandClass::from_cards(h2).index();
                weight[cell] += 1.0;
            }
        }

        let mut grand_total = 0.0;
        let mut grand_weight = 0.0;
        for a in HandClass::all() {
            assert!((table.get(a, a) - 0.5).abs() < 1e-9, "{a} vs itself");
            for b in HandClass::all() {
                let e = table.get(a, b);
                assert!(e.is_finite() && (0.0..=1.0).contains(&e), "{a} vs {b}: {e}");
                assert!(
                    (e + table.get(b, a) - 1.0).abs() < 1e-9,
                    "{a} vs {b} not complementary"
                );
                let w = weight[a.index() * CLASS_COUNT + b.index()];
                grand_total += w * e;
                grand_weight += w;
            }
        }
        // Averaged over everything, nobody has an edge.
        assert!((grand_total / grand_weight - 0.5).abs() < 1e-9);

        // Aces against a random hand: about 85.2% (Monte Carlo 0.8529 +- 0.0009; published 0.852).
        let aces = HandClass::from_name("AA").unwrap();
        let (mut sum, mut total_weight) = (0.0, 0.0);
        for b in HandClass::all() {
            let w = weight[aces.index() * CLASS_COUNT + b.index()];
            sum += w * table.get(aces, b);
            total_weight += w;
            if b != aces {
                assert!(table.get(aces, b) > 0.5, "aces should beat {b}");
            }
        }
        assert!((sum / total_weight - 0.852).abs() < 0.004);

        // Aces vs kings, averaged over suit combinations (Monte Carlo for one suit combination: 0.825).
        let kings = HandClass::from_name("KK").unwrap();
        assert!((table.get(aces, kings) - 0.82).abs() < 0.01);
    }
}
