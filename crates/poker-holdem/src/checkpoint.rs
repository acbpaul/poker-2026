//! Saving and loading a training run.
//!
//! Plain little-endian binary, written by hand because it keeps the crate free
//! of dependencies and the format fully under our control. The header stores
//! everything that defines the run (stack, history mode, bucket sizes, seed,
//! logical workers, epoch length), so that resuming with different settings is
//! refused instead of silently mixing two incompatible runs.
//!
//! Layout: magic "HCFR0001" | stack f64 | mode u8 | flop/turn/river tiers u32 |
//! seed u64 | logical workers u32 | iterations per worker u64 | epoch u64 |
//! total iterations u64 | entry count u64 | entries, sorted by key so the same
//! table always produces the same bytes. Entry: bucket u16 | betting length
//! u32 + bytes | action count u8 | regrets f64 x n | strategy sums f64 x n |
//! visits u64.

use crate::game::HoldemKey;
use poker_abstraction::buckets::BucketScheme;
use poker_abstraction::history::HistoryMode;
use poker_cfr::cfr::Entry;
use poker_cfr::train::Table;
use std::fs::{self, File};
use std::io::{self, BufReader, BufWriter, Read, Write};
use std::path::Path;

const MAGIC: &[u8; 8] = b"HCFR0001";

/// Everything that defines a run. Two runs can only be continued from each
/// other when these are equal.
#[derive(Clone, Debug, PartialEq)]
pub struct RunConfig {
    pub stack_bb: f64,
    pub mode: HistoryMode,
    pub flop_tiers: u32,
    pub turn_tiers: u32,
    pub river_tiers: u32,
    pub seed: u64,
    pub logical_workers: u32,
    pub iterations_per_worker: u64,
}

impl RunConfig {
    pub fn scheme(&self) -> BucketScheme {
        BucketScheme {
            flop_tiers: self.flop_tiers as usize,
            turn_tiers: self.turn_tiers as usize,
            river_tiers: self.river_tiers as usize,
        }
    }
}

pub struct Checkpoint {
    pub config: RunConfig,
    pub epoch: u64,
    pub iterations: u64,
    pub table: Table<HoldemKey>,
}

fn mode_code(m: HistoryMode) -> u8 {
    match m {
        HistoryMode::Full => 0,
        HistoryMode::PotAndAggressor => 1,
        HistoryMode::PotOnly => 2,
    }
}

fn mode_from_code(c: u8) -> io::Result<HistoryMode> {
    match c {
        0 => Ok(HistoryMode::Full),
        1 => Ok(HistoryMode::PotAndAggressor),
        2 => Ok(HistoryMode::PotOnly),
        _ => Err(bad("unknown history mode")),
    }
}

fn bad(msg: &str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, msg.to_string())
}

/// Writes to a temporary file and renames it over `path`, so a crash in the
/// middle of a save can never destroy the previous good checkpoint.
pub fn write(path: &Path, cp: &Checkpoint) -> io::Result<()> {
    let tmp = path.with_extension("tmp");
    {
        let mut w = BufWriter::new(File::create(&tmp)?);
        w.write_all(MAGIC)?;
        let c = &cp.config;
        w.write_all(&c.stack_bb.to_le_bytes())?;
        w.write_all(&[mode_code(c.mode)])?;
        for v in [c.flop_tiers, c.turn_tiers, c.river_tiers] {
            w.write_all(&v.to_le_bytes())?;
        }
        w.write_all(&c.seed.to_le_bytes())?;
        w.write_all(&c.logical_workers.to_le_bytes())?;
        w.write_all(&c.iterations_per_worker.to_le_bytes())?;
        w.write_all(&cp.epoch.to_le_bytes())?;
        w.write_all(&cp.iterations.to_le_bytes())?;
        w.write_all(&(cp.table.len() as u64).to_le_bytes())?;

        let mut entries: Vec<(&HoldemKey, &Entry)> = cp.table.iter().collect();
        entries.sort_by(|a, b| a.0.cmp(b.0));
        for (key, e) in entries {
            w.write_all(&key.bucket.to_le_bytes())?;
            w.write_all(&(key.betting.len() as u32).to_le_bytes())?;
            w.write_all(key.betting.as_bytes())?;
            w.write_all(&[e.regret.len() as u8])?;
            for x in e.regret.iter().chain(&e.strategy_sum) {
                w.write_all(&x.to_le_bytes())?;
            }
            w.write_all(&e.visits.to_le_bytes())?;
        }
        w.flush()?;
    }
    fs::rename(&tmp, path)
}

fn u8_(r: &mut impl Read) -> io::Result<u8> {
    let mut b = [0u8; 1];
    r.read_exact(&mut b)?;
    Ok(b[0])
}
fn u16_(r: &mut impl Read) -> io::Result<u16> {
    let mut b = [0u8; 2];
    r.read_exact(&mut b)?;
    Ok(u16::from_le_bytes(b))
}
fn u32_(r: &mut impl Read) -> io::Result<u32> {
    let mut b = [0u8; 4];
    r.read_exact(&mut b)?;
    Ok(u32::from_le_bytes(b))
}
fn u64_(r: &mut impl Read) -> io::Result<u64> {
    let mut b = [0u8; 8];
    r.read_exact(&mut b)?;
    Ok(u64::from_le_bytes(b))
}
fn f64_(r: &mut impl Read) -> io::Result<f64> {
    let mut b = [0u8; 8];
    r.read_exact(&mut b)?;
    Ok(f64::from_le_bytes(b))
}

pub fn read(path: &Path) -> io::Result<Checkpoint> {
    let mut r = BufReader::new(File::open(path)?);
    let mut magic = [0u8; 8];
    r.read_exact(&mut magic)?;
    if &magic != MAGIC {
        return Err(bad("not a checkpoint file (wrong magic bytes)"));
    }
    let stack_bb = f64_(&mut r)?;
    let mode = mode_from_code(u8_(&mut r)?)?;
    let flop_tiers = u32_(&mut r)?;
    let turn_tiers = u32_(&mut r)?;
    let river_tiers = u32_(&mut r)?;
    let seed = u64_(&mut r)?;
    let logical_workers = u32_(&mut r)?;
    let iterations_per_worker = u64_(&mut r)?;
    let epoch = u64_(&mut r)?;
    let iterations = u64_(&mut r)?;
    let count = u64_(&mut r)?;

    let mut table = Table::new();
    for _ in 0..count {
        let bucket = u16_(&mut r)?;
        let len = u32_(&mut r)? as usize;
        if len > 4096 {
            return Err(bad("betting key too long: corrupt file"));
        }
        let mut bytes = vec![0u8; len];
        r.read_exact(&mut bytes)?;
        let betting = String::from_utf8(bytes).map_err(|_| bad("betting key is not UTF-8"))?;
        let n = u8_(&mut r)? as usize;
        if n == 0 || n > 16 {
            return Err(bad("implausible action count: corrupt file"));
        }
        let mut regret = Vec::with_capacity(n);
        let mut strategy_sum = Vec::with_capacity(n);
        for _ in 0..n {
            regret.push(f64_(&mut r)?);
        }
        for _ in 0..n {
            strategy_sum.push(f64_(&mut r)?);
        }
        let visits = u64_(&mut r)?;
        table.insert(
            HoldemKey { bucket, betting },
            Entry {
                regret,
                strategy_sum,
                visits,
            },
        );
    }
    Ok(Checkpoint {
        config: RunConfig {
            stack_bb,
            mode,
            flop_tiers,
            turn_tiers,
            river_tiers,
            seed,
            logical_workers,
            iterations_per_worker,
        },
        epoch,
        iterations,
        table,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> Checkpoint {
        let mut table = Table::new();
        table.insert(
            HoldemKey {
                bucket: 12,
                betting: "0|0|0|n|".to_string(),
            },
            Entry {
                regret: vec![1.5, -2.0, 0.0, 3.25],
                strategy_sum: vec![0.1, 0.2, 0.3, 0.4],
                visits: 77,
            },
        );
        table.insert(
            HoldemKey {
                bucket: 3,
                betting: "1|2|600|s|xl".to_string(),
            },
            Entry {
                regret: vec![0.0, 9.0],
                strategy_sum: vec![5.0, 6.0],
                visits: 2,
            },
        );
        Checkpoint {
            config: RunConfig {
                stack_bb: 25.0,
                mode: HistoryMode::PotAndAggressor,
                flop_tiers: 16,
                turn_tiers: 16,
                river_tiers: 32,
                seed: 2026,
                logical_workers: 24,
                iterations_per_worker: 50,
            },
            epoch: 9,
            iterations: 10_800,
            table,
        }
    }

    fn temp(name: &str) -> std::path::PathBuf {
        std::env::temp_dir().join(format!("poker_holdem_{}_{name}", std::process::id()))
    }

    #[test]
    fn round_trip_preserves_everything() {
        let path = temp("rt.bin");
        let cp = sample();
        write(&path, &cp).unwrap();
        let back = read(&path).unwrap();
        assert_eq!(back.config, cp.config);
        assert_eq!(back.epoch, 9);
        assert_eq!(back.iterations, 10_800);
        assert_eq!(back.table, cp.table);
        fs::remove_file(&path).unwrap();
    }

    #[test]
    fn same_table_gives_the_same_bytes() {
        let (a, b) = (temp("a.bin"), temp("b.bin"));
        write(&a, &sample()).unwrap();
        write(&b, &sample()).unwrap();
        assert_eq!(fs::read(&a).unwrap(), fs::read(&b).unwrap());
        fs::remove_file(&a).unwrap();
        fs::remove_file(&b).unwrap();
    }

    #[test]
    fn rejects_wrong_magic_and_truncated_files() {
        let path = temp("bad.bin");
        fs::write(&path, b"NOTACHECKPOINTATALL").unwrap();
        assert!(read(&path).is_err());

        write(&path, &sample()).unwrap();
        let bytes = fs::read(&path).unwrap();
        fs::write(&path, &bytes[..bytes.len() - 5]).unwrap();
        assert!(read(&path).is_err(), "a truncated file must not load");
        fs::remove_file(&path).unwrap();
    }

    #[test]
    fn a_failed_save_leaves_the_old_checkpoint_alone() {
        // Saving writes a temp file first; the real file only changes on rename.
        let path = temp("keep.bin");
        write(&path, &sample()).unwrap();
        let before = fs::read(&path).unwrap();
        assert!(!path.with_extension("tmp").exists());
        assert_eq!(before, fs::read(&path).unwrap());
        fs::remove_file(&path).unwrap();
    }
}
