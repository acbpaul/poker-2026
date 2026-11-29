# Poker 2026: heads-up poker engine, tournament simulator, arena and CFR solvers (Rust)

> **If you are Claude and the user pasted or attached this file to start a new conversation:
> read the whole file first, then follow "How to resume" at the bottom.**
> This README is both project documentation and a handoff note. It records what has been
> built, what was decided and why, what the measurements showed, and exactly what comes next.
> Reality is the repository: if this file and the code disagree, the code (and git history and tests) win.

---

## 1. Project goal

A from-scratch rebuild (in Rust) of an old university project (`poker-usp`, Python) that
simulated heads-up poker tournaments and trained strategies with counterfactual regret
minimization (CFR). The new version has a hybrid goal:

- **Portfolio quality:** clean architecture, tests, documentation.
- **Reliable strategies:** sound and consistent strategies, with several different bots that
  are evaluated by playing against each other.

The user prefers **consistency over exploitability** as the headline goal. We do not chase an
exploitability number for the big games, but in tiny games (push/fold, Kuhn, Leduc) computing it
is cheap and is a valuable *correctness check* for the solver. "Consistent" is measured with
the proxies in section 7.

Escalation plan: heads-up first, then 3 players, then 4 players. The engine supports 2 to 6
seats from day one.

## 2. How to work with this user (instructions to Claude)

### Mindset and decisions
1. The user treats AI as a technical collaborator, not an answer machine. The goal is not only to
   finish the project but to understand, validate and improve it; reasoning matters as much as code.
2. **Optimize for correctness, not agreement.** Do not open by agreeing with the user's premise: test
   it first, and hold your position unless the user brings new, relevant information. Challenge weak
   designs with reasons and alternatives.
3. **Before significant changes:** describe the problem, present the realistic alternatives, discuss
   the trade-offs, recommend one, wait for the decision, then implement. Write code only when all needed
   details are known; if context is missing, ask first. Do not jump to code while an architecture
   decision is open.
4. **Label what you say:** facts, measurements, assumptions, hypotheses, recommendations. When a
   conclusion is uncertain, say so. (Example that worked: "the cash edge should give about 55% in the
   tournament; that is a back-of-envelope estimate", then a proposed test.)
5. Treat earlier decisions as part of the architecture unless there is a strong reason to revisit them.

### Evidence
6. **Never invent measurements and never present intuition as evidence.** A number that matters is
   computed, derived or benchmarked, or it is explicitly labeled an estimate. Count test numbers before
   stating them. History: Claude once stated wrong test counts, and a "few minutes" estimate for the
   equity table turned out to be 25.9 minutes against 45-60 minutes re-estimated; the user caught the
   first one. Distinguish theoretical gains from measured gains; profile before optimizing.
7. **Prototype first.** For any non-trivial logic (side pots, the hand state machine, statistics,
   solvers), prototype in Python inside the sandbox, check it against hand-computed cases and a
   random-play or property check, then translate to Rust and port the verified expectations as tests.
8. **Validate solvers on small games first** (Kuhn, Leduc, push/fold); use exploitability whenever
   it is cheap; build the simplest version that can be validated, add tests, then add complexity.
   A weaker but validated solver beats a sophisticated one whose correctness is unknown.
   Predict results from theory where possible and compare them with the measurements (it worked:
   shover vs calling station exactly 0, shover vs tight-aggressive close to the computed value).

### Code and Rust
9. **Code is always in English** (identifiers, comments, docstrings). Conversation can be English or
   Portuguese; follow the user's language. Comments explain the **why**, the chosen approach and the
   important invariants, not obvious syntax. The user likes optimized code but finds it too abstract
   without detailed comments.
10. The user is an experienced data analyst (SQL, Python, statistics/ML; likes CSV output they can
    slice) and a new Rust learner: explain Rust concepts (ownership, enums/match, traits, `Option`/
    `Result`, visibility, const generics...) briefly when they first matter, ideally in code comments
    and with analogies to Python.
11. Favor maintainability, correctness and reproducibility. Do not rewrite working modules or add
    abstractions before they solve a demonstrated problem; extend what exists. Treat legacy code as a
    source of requirements (the old tournament structure was reused), not just debt.
12. **Claude cannot compile or run Rust in its sandbox** (no toolchain, no network). Rust code is
    untested until the user runs it. Workflow: Claude writes, the user runs `cargo` and pastes the
    output, we discuss and fix. Perfection on the first try is not expected.

### Delivering code and running computations
13. **Label every code block with its exact path and the action:** new file, replace the whole file,
    or small edit (with exactly where). End with a numbered "run in order" list. History: a paste landed
    twice in `card.rs`, and bot code was pasted over `lib.rs`.
14. **Heavy computation goes to the user's PC** (Windows, a multi-core CPU that rayon uses fully, an RTX
    2060): give code to run there, with expected runtime, progress output and checkpoints for long jobs.
    Use the sandbox only for light prototypes.

### Communication and learning
15. Long technical discussions are fine when they carry substance. Avoid generic best-practice
    statements, motivational filler, shallow summaries and excessive certainty. Prefer concrete
    examples, trade-off analysis, first-principles reasoning and references to earlier decisions.
16. The user learns by building: small milestones, testable increments, visible progress. A good
    explanation answers: what are we doing, why, which alternatives were rejected, how do we know it works.
17. Plans can be revised at any time. Suggest topics or improvements whenever useful. At the end of each
    milestone, offer an updated "Progress log" and "Next step" for this README.

### Continuity
18. **Verify before major work:** ask the user for `git log --oneline`, `git status` and
    `cargo test --workspace`, and check whether this README is up to date. Git history, tests and code
    outrank documentation.

## 3. Environment

- Windows, PowerShell, **VS Code** with the `rust-analyzer` extension. Git for Windows.
- Project folder: `D:\poker` (Cargo workspace). GitHub repository: **private**.
- Before every commit: `cargo fmt`, `cargo clippy --workspace`, `cargo test --workspace`.
- `.gitignore` must contain `target/`, `.vs/`, `arena_*.csv`, `data/equity169.partial`,
  `data/equity169.csv`, `data/pushfold_*.csv`. **Committed data files:** `data/equity169.bin`,
  `data/pushfold_ante_0.00.bin`, `data/pushfold_ante_0.10.bin` (all small).
- GPU: NVIDIA RTX 2060 Mobile (6 GB). Enough for modest Deep CFR networks; how to use it from Rust
  (`burn` or `tch`, versus training in PyTorch and keeping Rust for engine and solver) is **undecided**
  and deferred to the Deep CFR stage.
- The `rand_chacha` crate renamed its trait `RngCore` to `Rng`; `deck.rs` already uses `Rng`.
- Clippy 1.100: a doc line directly after a bullet list needs a blank `//!` line before it.

## 4. Repository layout

```
D:\poker
├── Cargo.toml                    # [workspace] resolver = "3", members = ["crates/*"]
├── README.md                     # this file
├── data/                         # equity169.bin, pushfold_ante_0.00.bin, pushfold_ante_0.10.bin
└── crates
    ├── poker-core                # engine, evaluators, tournament, bot interface
    │   └── src: lib.rs card.rs eval.rs fast.rs deck.rs pot.rs hand.rs tournament.rs
    │            rng.rs observation.rs bot.rs test_util.rs (tests only)
    ├── poker-solver              # hand classes, equity table, push/fold solver
    │   └── src: lib.rs classes.rs symmetry.rs equity.rs pushfold.rs
    │            bin/build_equity.rs bin/solve_pushfold.rs
    ├── poker-bots                # baseline bots + the push/fold bot
    │   └── src: lib.rs baseline.rs heuristics.rs pushfold_bot.rs
    └── poker-arena               # duplicate matches, round robin, CSV; also a program
        └── src: lib.rs main.rs contestant.rs duplicate.rs cash.rs stats.rs error.rs
```

Dependencies: `poker-solver` -> `poker-core`; `poker-bots` -> `poker-core`, `poker-solver`;
`poker-arena` -> `poker-core`, `poker-bots`. Planned: a Deep CFR / MCCFR stage (location undecided).

### Module summary (what exists and its contract)

**poker-core**
- `card.rs`: `Card(u8)`, `index = rank * 4 + suit`, rank 0..=12 (deuce..ace), suit 0..=3 (`c d h s`).
  Parse/print "As", "Td". `parse_cards("As Kd 7c")`.
- `eval.rs` (reference evaluator, slow, obviously correct): `HandCategory`, `HandRank(u32)` (bigger =
  better, equal = tie), `evaluate5`, `evaluate7`, `evaluate_best` (5 to 7 cards). Cards must be distinct.
- `fast.rs`: `evaluate(&[Card]) -> HandRank` for 5 to 7 cards via two lazily built tables (flush table
  keyed by the suited cards' rank mask; non-flush tables keyed by the rank multiset through the
  combinatorial number system), generated by the reference evaluator and verified against it on every
  5-, 6- and 7-card hand. About 8.6M hands/s vs 0.5M for the reference (16.7x).
- `deck.rs`: `Deck::from_seed(u64)` (ChaCha8 + our own Fisher-Yates with rejection sampling),
  `Deck::stacked(&[Card])` (known cards on top, for tests). A golden test pins seed 2026 to
  `Kd 7s 9c 8d 9s Qd 6h Kc 2h 3d`.
- `pot.rs`: `build_pots` (main + side pots; an uncalled bet comes back as a single-eligible pot) and
  `distribute` (ties split; odd chips go clockwise from the seat left of the button).
- `hand.rs`: one hand as a state machine: `Hand::new(config, button, stacks, deck)`, `legal_actions()`,
  `apply(Action)`, `result()`, `events()`. `Action::{Fold, Check, Call, RaiseTo(total)}`. Rules and
  decisions: no-limit, min-raise = size of the last full raise; **short all-in raises do not reopen
  betting** (cumulative short all-ins neither); folding is illegal when checking is possible; **raises are
  capped at what the deepest live opponent could call** (no raise at all when every opponent is
  all-in); heads-up the button is the small blind, acts first preflop and last postflop; antes are dead
  money; if the big blind is short everyone still owes the full big blind; no burn cards; hole cards
  one at a time starting from the small blind; the button must be a seat with chips. 2 to 6 seats.
- `tournament.rs`: `BlindSchedule::classic()` (the old project's 15 levels, 10/20 up to 500/1000, 500-chip
  stacks) and `classic_with_antes()` (its commented-out 20-level structure); `LevelAdvance::{Never,
  EveryHands(n), Clock{...}}`, `Speed::{Zero, Regular, Turbo, Hyper}` (levels of 360/180/120 simulated
  seconds; a hand costs 5 s + 8 s per action, a deliberate change from the old flat ~15 s);
  `Tournament::next_hand()` / `record_hand()`; per-hand deck seeds from (match seed, hand number) with
  splitmix64 (pinned by tests); seed-dependent starting button; the button moves to the next seat with
  chips (not a "dead button"); finishing places (simultaneous busts: the bigger starting stack places
  higher, ties: higher seat number places higher); per-seat starting stacks.
- `rng.rs`: `SplitMix64` (our generator for bots/simulations, pinned to the published reference
  sequence) and `splitmix64()`.
- `observation.rs`: `Observation::new(&hand, seat)`: **own hole cards plus public information only**.
  A test proves opponents' cards do not leak. Helpers: `to_call`, `live_opponents`, `effective_stack(_bb)`.
- `bot.rs`: `trait Bot { name(); act(&mut self, &Observation, &LegalActions) -> Action }`, `play_hand`,
  `play_tournament`. **Illegal actions are loud errors** (`PlayError::IllegalAction`), never silently fixed.

**poker-solver**
- `classes.rs`: `HandClass` (169 starting-hand classes on the usual 13x13 chart: pairs on the diagonal,
  suited above, offsuit below; `index = row * 13 + col`), names like "AKs", combos per class.
- `symmetry.rs`: suit-relabeling orbits (`canonical_key`, `orbits_of`): 1,624,350 ordered matchups ->
  93,769 ordered orbits -> 47,008 distinct unordered matchups (46,761 to compute, 247 mirror-symmetric).
- `equity.rs`: `equity_with_board` (exact equity for any partial board), `EquityTable` (169 x 169
  all-in equities, file `data/equity169.bin`), `build_table_with` (parallel, checkpointed, resumable).
- `pushfold.rs`: the heads-up push/fold game (all amounts in big blinds, `S` = effective stack before
  blinds and antes, `a` = ante each): small blind folds -(0.5 + a); push and big blind folds +(1 + a);
  push and call S * (2 * equity - 1). Deal probabilities account for card removal. `PushFoldSolver`
  (CFR+: regret matching+, alternating updates, linear averaging), `exploitability`,
  `best_response_values`, `PushFoldTable` (stack grid + linear interpolation, file format, CSV,
  `push_threshold` / `call_threshold`), `build_table` (parallel over stack depths).
- Programs: `build_equity` (about 26 minutes, resumable) and `solve_pushfold` (about 9 s per ante).

**poker-bots**: `RandomBot` (seeded), `CallingStation`, `Shover`, `TightAggressive` (Chen preflop score;
shove/fold at <= 10 big blinds; postflop by made-hand category only; folds far too much to shoves),
`chen_score()`, and `PushFoldBot` (+ `PushFoldTables`): uses the solved table in exactly two spots, the
small blind's first decision (everyone before him folded, only the big blind behind) and the big blind
facing an all-in, for effective stacks up to 20 bb (`with_max_stack`); everything else (postflop, limps,
smaller raises, 3+ players, deeper stacks) goes to `TightAggressive`. The two ante tables (0 and 0.1 bb)
are blended linearly by the actual ante/big-blind ratio. Mixed strategies are sampled with a seeded
`SplitMix64`.

**poker-arena**: `Contestant` (name + factory building a fresh bot from a seed), `duplicate_pair`,
`round_robin` (parallel with rayon, deterministic), `standings`, `format_report`, `pairs_csv`;
`cash_duplicate` / `cash_round_robin` / `format_cash` / `cash_csv` (results carry their stack depth);
`wilson_interval`, `RunningStats`; `roster_with_push_fold(dir)`. The program
(`cargo run --release -p poker-arena -- [pairs] [seed] [cash_deals]`, defaults 500, 2026, 5000) runs
tournaments starting with 500, 400 and 200 chips (25, 20 and 10 big blinds; blinds start at 10/20) and
cash hands at 10 and 100 big blinds, and writes `arena_pairs_<chips>.csv` and `arena_cash.csv`.

**Test status (user-verified):** `poker-core` 72 passed + 5 ignored; `poker-bots` 17 passed;
`poker-arena` 15 passed; `poker-solver` all passing (count not recorded; its ignored tests are the
published-anchor check, the preflop Monte Carlo comparison, the full orbit counts and the built-table
integrity check). **Re-run `cargo test --workspace` at the start of the next session.**

## 5. Progress log (chronological)

1. **Audit of the old repo (`poker-usp`, Python).** Verified by running it; conclusion: do not build on
   it. Bugs: `threes()`/`quad()` inspected only the first card; `val^2` was XOR; preflop CFR compared hand
   strength as **strings** (`'T2o' > 'AKs'`); post-flop buckets came from the broken evaluator and ignored
   pair rank; the CFR game was Kuhn-shaped (P/B, one bet, fixed 3xBB size) with no stack depth, blind
   level or tournament equity. The old tournament structure (15 levels, stack 500, speeds 360/180/120 s)
   was reused.
2. **Decisions:** from scratch in Rust, staged and validated; reference + fast evaluator validated
   exhaustively; 2 to 6 seats from day one; legal-action layer vs abstraction layer; seeded reproducible
   RNG (explicit ChaCha8, never `StdRng`); structured hand histories for later opponent modeling (not
   built); bots see only their own cards and public information; Deep CFR last; CFR's Nash guarantee
   only holds for two-player zero-sum games, so for 3+ players reliability evidence comes from duplicate
   play and cross-bot comparison.
3. **Setup, cards, evaluators.** `evaluate5` verified on all 2,598,960 hands (category counts and 7,462
   distinct strengths); `evaluate7` on all 133,784,560 hands; `fast::evaluate` equals the reference on every
   5-, 6- and 7-card hand.
4. **Deck, pots, hand engine, tournament layer.** Logic prototyped in Python and verified (10
   hand-computed scenarios plus 30,000 random-play hands conserving chips) before porting. The prototype
   exposed the need to reject a small blind larger than the big blind.
5. **Observation, `Bot` trait, SplitMix64, baseline bots.**
6. **Arena.** Duplicate heads-up tournaments (same tournament seed twice, seats swapped) with Wilson
   intervals; duplicate cash hands in bb/100 with standard errors. Validated by theory: shover vs calling
   station exactly 0, shover vs tight-aggressive -131 +- 50 at 100 bb against about -148 computed from the
   Chen thresholds (the bot continues against a shove with 88 of 1326 combos = 6.6%; a random hand has
   about 30% equity against that range).
7. **Equity table.** Exact enumeration of all 1,712,304 boards for each of 46,761 distinct matchups:
   **25.9 minutes** on the user's PC. Values: AA vs KK 0.8195, AKs vs QQ 0.4605, AKo vs QQ 0.4324, AA vs
   72o 0.8820 (match published figures). Python Monte Carlo and exact flop/turn values cross-checked the
   Rust code.
8. **Push/fold solver.** CFR+ with 4000 iterations, stacks 1.0 to 20.0 bb in 0.1 steps, antes 0 and 0.1 bb.
   Prototyped in Python first (exploitability about 1e-8 on a synthetic table). Results on the real table:
   worst exploitability 1.9e-6 bb/hand (ante 0) and 1.4e-6 (ante 0.1). **Published anchors:** A2o call
   threshold 15.8 bb with no ante (published 15.8) and 18.0 with the 0.1 ante (published 18.1); T3s pushes
   and Q2o folds at 6 bb (no ante). At 10 bb with no ante the small blind pushes 58.3% of hands, the big
   blind calls 37.4%, small blind EV -0.045 bb/hand; with the ante: 61.7% / 41.2% / -0.049.
   ("10% ante" was read as 0.1 bb per player; the 18.0 vs 18.1 agreement supports that reading.)
9. **PushFoldBot + arena integration.** Git mishaps along the way (a nested `.git` from `cargo new`; bot
   code pasted over `lib.rs`; one test of mine wrong about the 10.0 bb boundary) were fixed.

## 6. Arena results (500 pairs per matchup, 5000 cash deals, seed 2026)

**Cash, first bot's result in bb/100 (+- = two standard errors):**

| stack | first bot | vs | result |
|---|---|---|---|
| 10 bb | calling-station | shover | +0.0 +- 0.0 |
| 10 bb | shover | tight-aggressive | +20.9 +- 9.3 |
| 10 bb | shover | push-fold | -32.5 +- 9.9 |
| 10 bb | tight-aggressive | push-fold | -16.5 +- 5.2 |
| 10 bb | calling-station | push-fold | -69.2 +- 8.7 |
| 10 bb | random | push-fold | -22.4 +- 8.4 |
| 100 bb | tight-aggressive | push-fold | +0.0 +- 0.0 (push-fold IS tight-aggressive at this depth) |
| 100 bb | shover | tight-aggressive | -131.4 +- 49.8 |
| 100 bb | shover | push-fold | -140.7 +- 48.4 |
| 100 bb | calling-station | tight-aggressive | -166.8 +- 14.4 |

At 10 bb in cash the push-fold bot beats every other bot with intervals clear of zero.

**Tournaments (win rate of the first bot, 1000 duplicate games per row), 25 bb start (500 chips):**
random vs calling-station 50.6%; random vs shover 44.5%; random vs tight-aggressive 71.7%; random vs
push-fold 53.3%; calling-station vs shover 50.0%; calling-station vs tight-aggressive 22.6%;
calling-station vs push-fold 28.8%; shover vs tight-aggressive 73.1%; **shover vs push-fold 55.1%
[52.0, 58.2]**; tight-aggressive vs push-fold 38.6%.

**Standings by starting stack** (share of all games won):

| start | 1st | 2nd | 3rd | 4th | 5th |
|---|---|---|---|---|---|
| 25 bb | shover 58.4 | push-fold 56.0 | random 55.0 | tight-aggressive 42.8 | calling-station 37.7 |
| 20 bb | push-fold 58.1 | shover 56.9 | random 52.8 | tight-aggressive 41.8 | calling-station 40.4 |
| 10 bb | push-fold 57.1 | shover 55.1 | random 48.6 | calling-station 46.1 | tight-aggressive 43.0 |

**Push-fold's win rate against the shover:** 44.9% at 25 bb, **53.4% [50.3, 56.5] at 20 bb**,
48.6% [45.5, 51.7] at 10 bb. Against random: 46.7%, 53.8%, 52.7%.

### What the results taught us
- **Fact:** the arena agrees with independent theory (see item 6 of the log) and the 500-chip tournament
  section reproduced exactly when re-run (determinism).
- **Measurement / explanation (supported):** the shover wins tournaments that start at 25 bb because the
  format favours it, not because shoving is strong in general: against this tight-aggressive bot shoving
  is profitable only below about 35 big blinds; at 100 bb it loses heavily.
- **Measurement (supported by the 20 bb test):** at 25 bb push-fold falls behind because for stacks above
  20 bb it IS the tight-aggressive bot (no solved strategy there), and tight-aggressive folds far too much
  to shoves. Starting at 20 bb, push-fold beats the shover.
- **Open puzzle (hypothesis, untested):** at 10 bb push-fold wins cash by a wide margin (+32.5 bb/100
  against the shover, about 0.33 bb per hand) but does NOT beat the shover or random in 10 bb tournaments.
  A back-of-envelope estimate (0.33 bb/hand x about 3.2 hands / 20 bb in play) suggests about 55%, so the
  observed 48.6% is clearly lower. Leading hypothesis: the table maximizes **chips**, a tournament rewards
  **winning every chip**, and with blinds eating about 7% of the chips per hand a chip is not worth the same
  at every stack size. The planned test is the tournament-equity solver (option A below).

## 7. Evaluating strategies ("consistency")

Head-to-head play is noisy and non-transitive, so:
- **Duplicate play** everywhere (done). AIVAT-style correction is a later option.
- A fixed pool of **baseline bots** (done: random, calling-station, shover, tight-aggressive, push-fold).
- **Confidence intervals** and results across many seeds; report tournament win rates AND cash bb/100
  (they can disagree: format effects, see section 6).
- **Sanity checks**, e.g. a stronger hand is never played less aggressively than a weaker one in the same spot.
- In small games (Kuhn, Leduc, push/fold) use known values and exploitability to validate solvers.
- Validate the arena itself with theory-based predictions for new bots, as done for the shover.

## 8. Roadmap and next steps

### NEXT STEP B: the 20-30 bb band (quick experiment)
Hypothesis: most of the 25 bb tournament deficit is the fallback. Plan (to confirm design before coding):
- Solve the push/fold table out to **30 bb** (grid 1.0 to 30.0, 291 depths; change `count` in
  `solve_pushfold`); both ante tables, a few seconds each.
- Let the bot use it up to 30 bb (`PushFoldBot::with_max_stack(30.0)`); add it to the arena as a **second
  contestant** (e.g. `push-fold-30`) next to the 20 bb version, so the effect is measured, not assumed.
- Caveat to keep visible: beyond roughly 15-20 bb push/fold is not an equilibrium of the full game
  (smaller raises and postflop play matter); this is an exploratory experiment, not a Nash claim.
- Measure: tournaments starting at 500 chips (25 bb), cash at 25 bb (add that depth to the arena), and
  compare push-fold-30 with push-fold, shover and tight-aggressive.

### Then option A: tournament-equity push/fold (tests the 10 bb hypothesis)
Solve the push/fold game with **win-probability** utilities instead of chips, by value iteration,
at a fixed blind level for a first version. Design notes:
- State: total chips T in big blinds and the small blind's chips x. `W(x)` = win probability of the
  player who is small blind with x chips; the big blind's value is `1 - W(T - x)`; roles swap each hand.
- Per state: a 169 x 169 constant-sum game whose payoffs are next-state win probabilities (fold, push and
  fold, push and call win/lose with the effective stack E = min(x, T - x)); solve with CFR+ (warm start);
  sweep all states until W converges; interpolate W between grid points (grid about 0.25 bb).
- Approximation to state openly: equity-linear utility treats ties as a mix of win and loss (the table has
  equities only).
- Open: how the strategy depends on (x, T) for the bot (a 2-D table over T), and later the blind schedule
  (state also includes the level). Expected cost: a few minutes per T on the user's PC (estimate).
- Success test: beats the shover in 10 bb tournaments (the chip-EV table does not).

### Then
- **Postflop abstraction** (user's idea: classify hands by made hand + nearby draws): leaning toward a
  hybrid, (strength tier from hand-strength percentile and potential) x (draw type); settle bucket counts,
  bet-size abstraction and state variables (effective stack in bb, position, pot, texture, action history).
- Abstracted MCCFR; Kuhn/Leduc validation as unit tests for the solver code.
- Optional detour: upgrade `TightAggressive` with draw-aware logic for a stronger arena opponent.
- 3-player, then 4-player strategies (arena needs seat rotations across permutations).
- Deep CFR (decide the framework then; RTX 2060 Mobile, 6 GB).
- Opponent modeling (VPIP/PFR/aggression-style statistics) on top of a sound base strategy.
- Optional: optimize the fast evaluator if profiling demands it; add `criterion` benchmarks.

## 9. Useful commands

```powershell
cargo fmt
cargo clippy --workspace
cargo test --workspace                                              # default (fast) tests
cargo test --release -p poker-core -- --ignored                     # exhaustive evaluator proofs (minutes)
cargo run --release -p poker-solver --bin build_equity              # equity table (~26 min, resumable)
cargo run --release -p poker-solver --bin solve_pushfold            # push/fold tables (~20 s)
cargo test --release -p poker-solver published -- --ignored --nocapture   # published-chart anchors
cargo run --release -p poker-arena -- 500 2026 5000                 # arena: pairs, seed, cash deals
```

## 10. How to resume (Claude, read this)

1. Read this README fully. Do not rewrite finished modules; extend them.
2. Ask the user to run and paste `git log --oneline`, `git status` and `cargo test --workspace`
   (confirm the `poker-solver` test count and that the push-fold bot and arena changes are committed).
3. The next step is **B** (section 8). First confirm the design with the user in one short message
   (alternatives, trade-offs, recommendation), then write the code in small testable pieces, following
   section 2 (prototype and verify in Python first where it makes sense; hand heavy computations to the
   user's PC as code to run).
4. When the user reports results, discuss them before moving on, label facts vs hypotheses, and after
   each milestone offer an updated Progress log and Next step for this README.
