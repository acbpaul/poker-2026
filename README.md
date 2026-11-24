# Poker 2026: heads-up poker engine, tournament simulator and CFR solvers (Rust)

> **If you are Claude and the user pasted or attached this file to start a new conversation:
> read the whole file first, then follow "How to resume" at the bottom.**
> This README is both project documentation and a handoff note. It records what has been
> built, what was decided and why, and exactly what comes next.

---

## 1. Project goal

A from-scratch rebuild (in Rust) of an old university project (`poker-usp`, Python) that
simulated heads-up poker tournaments and trained strategies with counterfactual regret
minimization (CFR). The new version has a hybrid goal:

- **Portfolio quality:** clean architecture, tests, documentation.
- **Reliable strategies:** sound and consistent strategies, with several different bots that
  can be evaluated by playing against each other.

The user prefers **consistency over exploitability**. We do not chase an exploitability
metric as the main target; we define "consistent" through measurable proxies (see section 6).

Escalation plan: heads-up first, then 3 players, then 4 players. The engine supports 2 to 6
seats from day one.

## 2. How to work with this user (instructions to Claude)

1. **Do not open by agreeing with the user's premise.** Test it first. Hold your position
   unless the user brings new, relevant information.
2. **Write code only when all needed details are known.** If a piece of context is missing,
   ask before developing code. **Suggest alternatives before we commit** to a solution, and
   wait for a decision.
3. **Code is always in English** (identifiers, comments, docstrings). Conversation can be
   English or Portuguese; follow the user's language.
4. **Comments must explain the "why"**, not only the "what". The user likes optimized code
   but finds it too abstract without detailed comments.
5. The user learns by building ("build and learn"). They have a strong data background
   (SQL, Python, statistics/ML) but are **new to Rust**: explain Rust concepts (ownership,
   enums/match, traits, `Option`/`Result`, visibility, const generics...) briefly when they first
   appear in code, ideally inside the code comments.
6. **Claude cannot compile or run Rust in its sandbox** (no toolchain, no network). All Rust
   code Claude writes is untested until the user runs it. The workflow is: Claude writes,
   the user runs `cargo` and pastes the output, we discuss and fix. Keep steps small. Perfection on
   the first try is not expected.
7. Plans can be revised at any time. Suggest topics or improvements whenever useful.
8. At the end of each milestone, offer an updated "Progress log" and "Next step" section for
   this README.

## 3. Environment

- Windows, PowerShell, **VS Code** with the `rust-analyzer` extension. Git for Windows.
- Project folder: `D:\poker` (Cargo workspace; the folder name is `poker`).
- GitHub repository: **private**, created from the GitHub website with no README, no
  `.gitignore` and no license initially.
- GPU: NVIDIA RTX 2060 Mobile (6 GB). Enough for modest Deep CFR networks; how to use it
  from Rust (`burn` or `tch`, versus training in PyTorch and keeping Rust for engine and
  solver) is **undecided** and deferred to the Deep CFR stage.
- Before every commit: `cargo fmt`, `cargo clippy`, `cargo test`.

## 4. Repository layout

```
D:\poker
├── Cargo.toml                    # [workspace] resolver = "3", members = ["crates/*"]
├── .gitignore                    # must contain: target/  and  .vs/
├── README.md                     # this file
└── crates
    └── poker-core
        ├── Cargo.toml
        └── src
            ├── lib.rs            # declares modules; test_util is #[cfg(test)]
            ├── card.rs           # Card, parsing, display
            ├── eval.rs           # reference evaluator (slow, obviously correct)
            ├── fast.rs           # fast table-based evaluator
            └── test_util.rs      # test helpers (combinations, xorshift RNG, random cards)
```

Planned future crates (not created yet): `poker-bots`, `poker-solver`, `poker-arena`.

### Module summary (what exists and its contract)

- **`card.rs`**: `Card(u8)`, `index = rank * 4 + suit`, rank 0..=12 (deuce..ace), suit 0..=3
  (`c d h s`). `Card::new(rank, suit) -> Option<Card>`, `Card::from_index`, `Card::all()`,
  `rank()`, `suit()`, `index()`. Parses and prints "As", "Td", "2c" (`FromStr`, `Display`).
  `parse_cards("As Kd 7c") -> Result<Vec<Card>, ParseCardError>`.
- **`eval.rs`** (reference evaluator): `HandCategory` (enum, declaration order = strength),
  `HandRank(u32)` (category in bits 20+, then five 4-bit tiebreak ranks; **bigger = better**,
  equal = tie). `evaluate5(&[Card; 5])`, `evaluate7(&[Card; 7])` (max over the 21 five-card
  subsets), `evaluate_best(&[Card])` for 5 to 7 cards. `HandRank::value()`, `category()`,
  and `pub(crate) from_raw()`. **Precondition: cards are distinct** (duplicates panic via
  `unreachable!`).
- **`fast.rs`**: `evaluate(&[Card]) -> HandRank` for 5 to 7 distinct cards (length checked,
  distinctness not checked). Two tables built lazily with `LazyLock` from the reference:
  - *flush table*: if 5+ cards share a suit, index = 13-bit rank mask of the suited cards
    (with 7 cards, quads/full house cannot coexist with a flush, so the best hand is a flush or
    straight flush);
  - *non-flush tables* (k = 5, 6, 7 cards): index = combinatorial number system over the
    sorted rank multiset (`multiset_index`, `BINOMIAL` built by a `const fn`); table sizes
    6188 / 18564 / 50388.
  Same `HandRank` values as the reference.
- **`test_util.rs`** (tests only): `for_each_combination::<K>`, `XorShift64`,
  `random_cards::<K>`.

## 5. Progress log (chronological)

### Step 1: audit of the old repo (`poker-usp`, Python)
Verified by running the code (not just reading it). Conclusion: do **not** build on it.
- `threes()` and `quad()` only inspect the first card (a loop returns on its first iteration),
  so trips like `[2,3,9,9,9]` are not detected unless the trips rank is the highest card.
- `val^2` is XOR in Python (`14^2 = 12`), not a square.
- Preflop CFR compared hand strength as **strings** (`'T2o' > 'AKs'` is `True`). The trained table
  reflects it (T2o and J7o always bet, KK folds 77% facing a bet).
- Post-flop abstraction used 15 buckets from the broken evaluator and did not distinguish pair rank.
- CFR game was Kuhn-shaped (P/B actions, one bet, fixed 3xBB size), with no stack depth, blind
  level or tournament equity in the payoffs. The tournament layer lived only in the simulator.
- Stray unrelated files (`test_structure.py`, `test_detector.py`: a speeding-event detector)
  and an empty README.
- Old tournament structure, as read from the old code (verify there if it matters): about
  500-chip stacks, 15 blind levels, similar to PokerStars at the time.

### Step 2: decisions
- Rebuild from scratch in Rust, staged and validated at each stage.
- Direction: portfolio quality + reliable strategies; bots evaluated against each other.
- Hand-rolled evaluator (learning piece) with a **reference + fast** pair, validated exhaustively.
- Engine supports **2 to 6 seats** with side pots from the start.
- **Legal-action layer vs abstraction layer:** the engine accepts any legal no-limit raise;
  discretizing bet sizes belongs to bots and solvers.
- **Seeded, reproducible RNG:** use an explicitly named generator (`rand_chacha::ChaCha8Rng`),
  **not** `StdRng` (its algorithm may change between `rand` versions and break replays).
- Engine records structured **hand histories** (who acted, what, with what pot and stacks) so
  opponent modeling can be added later without touching the engine.
- Opponent modeling: **later**, as an exploit layer on top of a sound base strategy, shifting
  it only slightly and only as far as the evidence supports. Not built yet.
- State abstraction for solvers must include: effective stack in big blinds, position, pot size,
  board texture, each player's stack, action history, and hand potential per phase, simplified
  wherever possible to keep computation reasonable.
- Caveat for 3+ players: CFR's Nash convergence guarantee only holds for two-player zero-sum
  games. Strong play is still possible (Pluribus), but reliability evidence will lean on duplicate-play
  results and cross-bot comparison, not proofs.
- Deep CFR comes **last**, validated against tabular solutions.
- Tournament structure must be configurable (blind schedule, speed, stacks, antes).

### Step 3: environment setup
Rust (rustup, MSVC build tools), VS Code + rust-analyzer, Git, Cargo workspace
(`cargo new crates/poker-core --lib`), first `cargo test` passed.

### Step 4: `card.rs` + reference evaluator (`eval.rs`)
- Exhaustive tests over all 2,598,960 five-card hands: category counts and exactly 7,462
  distinct strengths match the known values.
- Exhaustive seven-card test (all 133,784,560 hands, `#[ignore]`d, run with `--release`):
  category counts match known values. Took about 121 s (about 1.1M hands/s including enumeration).

### Step 5: fast evaluator (`fast.rs`)
- `fast::evaluate` equals the reference on **every** 5-, 6- and 7-card hand (exhaustive ignored
  tests, about 145 s total in release) plus 300k random hands in the default test run.
- Benchmark (release, 1M random 7-card hands): **fast 8.57M hands/s, reference 0.51M hands/s,
  16.7x speedup.** The speedup is more modest than hoped; likely per-call overhead (lazy-table check,
  length assert, 13-step loop in `multiset_index`). Deliberately **not optimized yet**: optimize
  only if profiling shows the evaluator is a bottleneck in the solver.
- Default `cargo test`: 12 passed, 4 ignored (the ignored ones are the exhaustive 6-card,
  7-card (x2) and the benchmark).

### Step 6: Git and GitHub
- `.vs/` (Visual Studio's local index) must be in `.gitignore` together with `target/`.
- `cargo new` had created a nested `.git` inside `crates/poker-core`; it had no commits and was
  deleted (`Remove-Item -Recurse -Force crates\poker-core\.git`).
- Local branch renamed to `main`. Private GitHub repo created with README, `.gitignore` and
  license **off** to avoid unrelated histories.
- **Verify at the start of the next session** that the first commit was pushed
  (`git log --oneline`, `git status`).

## 6. Evaluating strategies ("consistency")

Because head-to-head play is noisy and non-transitive (A beats B, B beats C, C beats A), the arena
must use:
- **Duplicate play:** every deal is played from both seats (ideally with AIVAT-style variance
  correction later).
- Fixed pool of **baseline bots** (random, always-call, tight-aggressive heuristic, push/fold chart...).
- Win-rate **confidence intervals** and results across many seeds.
- **Sanity checks:** e.g., a stronger hand is never played less aggressively than a weaker one in the same spot.
- Where a game is small enough (Kuhn, Leduc), use known game values to validate solvers.

## 7. Roadmap and next step

### NEXT STEP: single-hand game engine (`poker-core`)
Proposed defaults. The user said the next steps are agreed, but these engine defaults were not
confirmed one by one, so **confirm quickly at the start** and then build:
- Standard no-limit hold'em, TDA-style: a raise must be at least the size of the previous raise;
  an all-in that is not a full raise does **not** reopen betting.
- Heads-up: the button posts the small blind, acts first preflop and last postflop.
- Odd chips go to the first player left of the button.
- 2 to 6 seats, side pots from the start.
- Antes supported as a per-hand setting (so tournament levels can add them).
- Deterministic deck shuffle from a seed with `ChaCha8Rng`. This is the **first external crate**
  (`rand_chacha`, plus `rand_core` if needed); show the user how to add it (`cargo add`).
- Every hand produces a structured event log (hand history).
- Interface: `legal_actions()` and `apply(action)`. The engine knows nothing about bots or strategy.
- Tests: scenario-based (known hands with hand-computed results), side-pot cases, min-raise edge
  cases, and a property check that chips are conserved over thousands of random hands.

### Later phases
1. **Tournament layer:** configurable blind schedule (levels, speed, antes, stacks), elimination,
   match winner. Start from the old PokerStars-like structure, then allow variations.
2. **Bot interface and baseline bots:** every strategy implements one `act(state)` interface
   (solver output, heuristic, random, neural agent are interchangeable).
3. **Arena:** duplicate matches, confidence intervals, round-robin reports.
4. **Solvers, in stages:** Kuhn/Leduc validation (known values), then a heads-up tournament
   push/fold solver (CFR+ vectorized over the 169 starting hands, match win probability as terminal
   utility, over stack x blind level), then abstracted MCCFR with card/bet abstraction.
5. **Multiplayer:** 3-player, then 4-player strategies, with state simplification.
6. **Deep CFR** (decide the framework then; GPU is an RTX 2060 Mobile, 6 GB).
7. Optional: opponent modeling layer (VPIP/PFR/aggression-style statistics) on top of a sound base.
8. Optional: optimize the fast evaluator if profiling demands it; add `criterion` benchmarks.

## 8. Useful commands

```powershell
cargo fmt
cargo clippy
cargo test                                          # default (fast) tests
cargo test --release -- --ignored                   # exhaustive evaluator proofs (a few minutes)
cargo test --release benchmark -- --ignored --nocapture   # evaluator speed comparison
```

## 9. How to resume (Claude, read this)

1. Read this README fully. Do not rewrite finished modules; extend them.
2. Ask the user to run and paste: `git log --oneline`, `git status`, and `cargo test`, so you know the
   real state (this file may be slightly behind).
3. Confirm the engine defaults in section 7 (one short message), then write the engine in small,
   testable pieces, following section 2.
4. When the user reports test results, discuss them before moving on. After each milestone, offer
   an updated Progress log and Next step for this README.
