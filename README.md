# Poker 2026: heads-up poker engine, tournament simulator, arena and CFR solvers (Rust)

> **If you are Claude and the user pasted or attached this file to start a new conversation:
> read the whole file first, then follow "How to resume" at the bottom.**
> This README is both project documentation and a handoff note. It records what has been
> built, what was decided and why, what the measurements showed, and exactly what comes next.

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
the proxies in section 6.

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
5. The user learns by building ("build and learn"). They are a data analyst (strong SQL,
   Python, statistics/ML; they like CSV output they can slice themselves) but are **new to
   Rust**: explain Rust concepts (ownership, enums/match, traits, `Option`/`Result`, visibility,
   const generics...) briefly when they first appear in code, ideally inside the code comments.
6. **Claude cannot compile or run Rust in its sandbox** (no toolchain, no network). All Rust
   code Claude writes is untested until the user runs it. The workflow is: Claude writes,
   the user runs `cargo` and pastes the output, we discuss and fix. Perfection on the first
   try is not expected.
7. **Verify before you assert.** What worked well: for any non-trivial logic (side pots, the
   hand state machine, statistics), first prototype it in Python inside the sandbox, check it
   against hand-computed cases and a random-play property check, then translate to Rust and
   port the verified expectations as tests. Never state a number (test counts, probabilities,
   win rates) without computing or counting it. (Once a test count was stated wrongly; the user
   caught it.)
8. Plans can be revised at any time. Suggest topics or improvements whenever useful.
9. At the end of each milestone, offer an updated "Progress log" and "Next step" section for
   this README.

## 3. Environment

- Windows, PowerShell, **VS Code** with the `rust-analyzer` extension. Git for Windows.
- Project folder: `D:\poker` (Cargo workspace).
- GitHub repository: **private**. Before every commit: `cargo fmt`, `cargo clippy --workspace`,
  `cargo test --workspace`. `.gitignore` must contain `target/`, `.vs/`, `arena_pairs.csv`,
  `arena_cash.csv`.
- GPU: NVIDIA RTX 2060 Mobile (6 GB). Enough for modest Deep CFR networks; how to use it
  from Rust (`burn` or `tch`, versus training in PyTorch and keeping Rust for engine and
  solver) is **undecided** and deferred to the Deep CFR stage.
- The `rand_chacha` crate (used for the deck shuffle) renamed its trait `RngCore` to `Rng`;
  `deck.rs` already uses `Rng`.

## 4. Repository layout

```
D:\poker
├── Cargo.toml                    # [workspace] resolver = "3", members = ["crates/*"]
├── README.md                     # this file
└── crates
    ├── poker-core                # engine, evaluator, tournament, bot interface
    │   └── src: lib.rs card.rs eval.rs fast.rs deck.rs pot.rs hand.rs tournament.rs
    │            rng.rs observation.rs bot.rs test_util.rs (tests only)
    ├── poker-bots                # baseline bots
    │   └── src: lib.rs baseline.rs heuristics.rs
    └── poker-arena               # duplicate matches, round robin, CSV; also a program
        └── src: lib.rs main.rs contestant.rs duplicate.rs cash.rs stats.rs error.rs
```

Planned crates (not created yet): `poker-solver`.

### Module summary (what exists and its contract)

**poker-core**
- `card.rs`: `Card(u8)`, `index = rank * 4 + suit`, rank 0..=12 (deuce..ace), suit 0..=3
  (`c d h s`). Parse/print "As", "Td". `parse_cards("As Kd 7c")`.
- `eval.rs` (reference evaluator, slow, obviously correct): `HandCategory`, `HandRank(u32)`
  (bigger = better, equal = tie), `evaluate5`, `evaluate7`, `evaluate_best` (5 to 7 cards).
  Precondition: distinct cards.
- `fast.rs`: `evaluate(&[Card]) -> HandRank` for 5 to 7 cards. Two lazily built tables
  (flush table keyed by the suited cards' rank mask; non-flush tables keyed by the rank multiset via
  the combinatorial number system), generated by the reference evaluator and verified against
  it on every 5-, 6- and 7-card hand. About 8.6M hands/s vs 0.5M for the reference (16.7x).
- `deck.rs`: `Deck::from_seed(u64)` (ChaCha8 + our own Fisher-Yates and rejection sampling),
  `Deck::shuffled(&mut rng)`, `Deck::stacked(&[Card])` (known cards on top, for tests),
  `deal()`. A golden test pins the shuffle: seed 2026 deals `Kd 7s 9c 8d 9s Qd 6h Kc 2h 3d`.
- `pot.rs`: `build_pots(contributions, folded)` (main + side pots, uncalled bets come back as
  a single-eligible pot) and `distribute(pots, ranks, button)` (ties split, odd chips go clockwise
  from the seat left of the button).
- `hand.rs`: one hand as a state machine. `Hand::new(config, button, stacks, deck)`,
  `legal_actions()`, `apply(Action)`, `result()`, `events()` (full hand history).
  `Action::{Fold, Check, Call, RaiseTo(total)}`. Rules and decisions: standard no-limit,
  min-raise = size of the last full raise; **short all-in raises do not reopen betting**
  (cumulative short all-ins do not either); folding is illegal when checking is possible;
  **raises are capped at what the deepest live opponent could call** (no raise at all when every
  opponent is all-in); heads-up the button is the small blind, acts first preflop and last
  postflop; antes are dead money; if the big blind is short, everyone still owes the full big
  blind; no burn cards; hole cards dealt one at a time starting from the small blind; button must
  be a seat with chips. 2 to 6 seats.
- `tournament.rs`: `BlindSchedule::classic()` (the old project's 15 levels, 10/20 up to
  500/1000, stack 500) and `classic_with_antes()` (the old project's commented-out 20-level
  structure); `LevelAdvance::{Never, EveryHands(n), Clock{...}}` and `Speed::{Zero, Regular,
  Turbo, Hyper}` (levels of 360/180/120 simulated seconds; each hand costs 5 s + 8 s per
  action, a deliberate improvement on the old flat ~15 s); `Tournament` with `next_hand()` /
  `record_hand()`; per-hand deck seeds derived from (match seed, hand number) with
  splitmix64 (pinned by tests); seed-dependent starting button; button moves to the next seat with
  chips (not a "dead button"); finishing places (simultaneous busts: bigger starting stack
  places higher, ties: higher seat number places higher); per-seat starting stacks so any
  chip distribution can be a starting state.
- `rng.rs`: `SplitMix64` (our own generator for bots/simulations, pinned to the published
  reference sequence) and `splitmix64()`.
- `observation.rs`: `Observation::new(&hand, seat)`: what a bot may see: **its own hole cards
  plus public information only** (board, pot, bets, stacks, folded flags, action history). A test
  proves opponents' cards do not leak. Helpers: `to_call`, `live_opponents`, `effective_stack(_bb)`.
- `bot.rs`: `trait Bot { name(); act(&mut self, &Observation, &LegalActions) -> Action }`,
  `play_hand`, `play_tournament`. **Illegal actions are loud errors** (`PlayError::IllegalAction`),
  never silently fixed.

**poker-bots**: `RandomBot` (seeded), `CallingStation`, `Shover`, `TightAggressive`
(Chen preflop score; push/fold at <= 10 big blinds; postflop by made-hand category only),
`chen_score()` (verified against known values). They are yardsticks, not strong players.

**poker-arena**: `Contestant` (name + factory building a fresh bot from a seed),
`duplicate_pair`, `round_robin` (parallel with rayon, deterministic), `Matchup`/`standings`/
`format_report`/`pairs_csv`; `cash_duplicate`/`cash_round_robin`/`format_cash`/`cash_csv`;
`wilson_interval`, `RunningStats`. Run it:
`cargo run --release -p poker-arena -- [pairs] [seed] [cash_deals]` (defaults 500, 2026, 5000);
writes `arena_pairs.csv` and `arena_cash.csv`.

## 5. Progress log (chronological)

1. **Audit of the old repo (`poker-usp`, Python).** Verified by running it; conclusion: do not
   build on it. Bugs: `threes()`/`quad()` inspected only the first card; `val^2` was XOR;
   preflop CFR compared hand strength as **strings** (`'T2o' > 'AKs'`); post-flop buckets came from the
   broken evaluator and ignored pair rank; the CFR game was Kuhn-shaped (P/B, one bet, fixed 3xBB
   size) with no stack depth, blind level or tournament equity; stray unrelated test files and an empty
   README. The old tournament structure (15 levels, stack 500, speeds 360/180/120 s) was reused.
2. **Decisions:** from scratch in Rust, staged and validated; reference + fast evaluator pair
   validated exhaustively; 2 to 6 seats from day one; legal-action layer vs abstraction layer;
   seeded reproducible RNG (explicit ChaCha8, never `StdRng`); structured hand histories for
   later opponent modeling (modeling itself not built); bots see only their own cards and public
   information; Deep CFR last; CFR's Nash guarantee only holds for two-player zero-sum games, so for
   3+ players reliability evidence comes from duplicate play and cross-bot comparison.
3. **Setup, cards, evaluators.** `evaluate5` verified on all 2,598,960 hands (category counts
   and 7,462 distinct strengths); `evaluate7` on all 133,784,560 hands; `fast::evaluate` equals
   the reference on every 5-, 6- and 7-card hand.
4. **Deck, pots, hand engine, tournament layer.** Logic prototyped in Python and verified
   (10 hand-computed scenarios, plus 30,000 random-play hands conserving chips) before porting.
   The prototype exposed the need to reject a small blind larger than the big blind.
5. **Observation, `Bot` trait, SplitMix64, baseline bots.** `poker-core` has 72 passing tests
   and 5 ignored (user-verified). The ignored ones are the exhaustive evaluator proofs, the
   benchmark and the golden-order printer. `poker-bots` and `poker-arena` also have unit tests; **re-run
   `cargo test --workspace` at the start of the next session and confirm the counts** (my count:
   9 and 13).
6. **Arena.** Duplicate heads-up tournaments (same tournament seed twice, seats swapped) with
   Wilson intervals, and duplicate cash hands at 100 big blinds in bb/100 with standard errors.

### Arena results (500 pairs per matchup, 5000 cash deals, seed 2026)

Tournaments (500 chips = 25 big blinds at the start, classic schedule, regular speed):

| first bot | vs | first bot's win rate (95%) |
|---|---|---|
| random | calling-station | 50.6% [47.5, 53.7] |
| random | shover | 44.5% [41.4, 47.6] |
| random | tight-aggressive | 71.7% [68.8, 74.4] |
| calling-station | shover | 50.0% [46.9, 53.1] (1.0 hands per game) |
| calling-station | tight-aggressive | 22.6% [20.1, 25.3] |
| shover | tight-aggressive | 73.1% [70.3, 75.8] |

Standings: shover 59.5%, random 55.6%, tight-aggressive 44.2%, calling-station 40.7%.

Cash (bb/100, first bot's result): random vs calling-station -39.3 +- 65.7; random vs shover
-278.7 +- 101.8; random vs tight-aggressive -112.7 +- 37.4; calling-station vs shover
+0.0 +- 0.0; calling-station vs tight-aggressive -166.8 +- 14.4; shover vs tight-aggressive
-131.4 +- 49.8.

### What the results taught us

- **The arena agrees with independent theory.** shover vs calling-station is exactly 0 (both always
  all-in preflop; in a duplicate pair the same board decides both games with cards swapped, so
  results cancel exactly). shover vs tight-aggressive in cash was predicted at about -148 bb/100
  from the Chen thresholds (the bot continues against a shove with 88 of 1326 combos = 6.6%; a random
  hand has about 30% equity against that range) and measured -131 +- 50.
- **The shover wins the tournaments because of the format, not because shoving is strong.**
  Against this tight-aggressive bot shoving is profitable only below about 35 big blinds; the tournaments start at
  25 and the blinds climb. At 100 big blinds it loses heavily.
- **Implication for the solver:** at these depths the right strategy is push/fold, and a solved
  strategy calls shoves far wider than 6.6%. A solved strategy must beat the shover. The baseline
  tight-aggressive bot folds far too much to shoves and ignores draws, so it is a weak opponent.

## 6. Evaluating strategies ("consistency")

Head-to-head play is noisy and non-transitive (A beats B, B beats C, C beats A), so:
- **Duplicate play** everywhere (already in the arena). AIVAT-style correction is a later option.
- A fixed pool of **baseline bots** (current four; add the push/fold solver and a draw-aware
  tight-aggressive bot).
- **Confidence intervals** and results across many seeds; report tournament win rates AND cash bb/100
  (they can disagree: format effects).
- **Sanity checks**, e.g. a stronger hand is never played less aggressively than a weaker one in the same spot.
- In small games (Kuhn, Leduc, push/fold) use known values and exploitability to validate solvers.
- The arena itself is validated by theory-based predictions (see results above); keep doing that
  for new bots.

## 7. Roadmap and next steps

### NEXT STEP (agreed order): 1) push/fold solver, 2) postflop abstraction, then the rest

**Push/fold solver (heads-up).** The user confirmed this order. Settle these design details at
the start (propose alternatives first, as always):
- **Equity table:** all-in equity between the 169 starting-hand classes (exact enumeration with
  suit symmetry, or sampling), computed once with the fast evaluator in parallel (rayon) and cached
  to a file.
- **Game model:** small blind pushes or folds; big blind calls or folds; effective stacks from
  roughly 1 to 20+ big blinds; antes supported. Start with **chip-EV** payoffs.
- **Tournament value:** then replace chip-EV with match win probability as the terminal utility,
  computed by value iteration over (stack, blind level) using the solved push/fold strategies,
  as planned originally. Whether the first version should already use it is an open question.
- **Solver:** CFR+ (regret matching+) vectorized over the 169 classes; average strategy.
- **Validation:** compare to published push/fold Nash charts; exploitability via best response
  (cheap in this tiny game) as a correctness check; check that it beats `Shover` and
  `TightAggressive` in the arena.
- **Integration:** a `Bot` implementation (e.g. `PushFoldBot`) in the new `poker-solver` crate (or
  poker-bots); decide what it does beyond the push/fold depth (fall back to a heuristic bot).

**Postflop abstraction (after push/fold).** The user proposed classifying hands by made hand and
nearby draws (as the old code did) to decide actions. Assessment: right concept (information
abstraction), but categories alone are too coarse (top pair vs bottom pair; kickers) and it does not
apply to push/fold. Options discussed: (1) made hand + draw flags with pair-rank tiers and outs count;
(2) equity-based buckets (hand-strength percentile on the board + potential to improve, clustered);
(3) hybrid: strength tier from (2) crossed with draw type from (1). **Leaning toward (3).** Details to
settle then: bucket counts per street, bet-size abstraction, state variables (effective stack in big
blinds, position, pot, board texture, action history).

### Later phases
- Abstracted MCCFR for larger heads-up games; Kuhn/Leduc validation as unit tests for the solver code.
- Optional detour: upgrade `TightAggressive` with draw-aware logic for a stronger arena opponent.
- 3-player, then 4-player strategies (arena needs seat rotations across permutations).
- Deep CFR (decide the framework then; RTX 2060 Mobile, 6 GB).
- Opponent modeling layer (VPIP/PFR/aggression-style statistics) on top of a sound base strategy.
- Optional: optimize the fast evaluator if profiling demands it; add `criterion` benchmarks.

## 8. Useful commands

```powershell
cargo fmt
cargo clippy --workspace
cargo test --workspace                                       # default (fast) tests
cargo test --release -p poker-core -- --ignored              # exhaustive evaluator proofs (minutes)
cargo test --release -p poker-core benchmark -- --ignored --nocapture   # evaluator speed
cargo run --release -p poker-arena -- 500 2026 5000          # arena: pairs, seed, cash deals
```

## 9. How to resume (Claude, read this)

1. Read this README fully. Do not rewrite finished modules; extend them.
2. Ask the user to run and paste: `git log --oneline`, `git status` and `cargo test --workspace`,
   so you know the real state (this file may be slightly behind), and to confirm the test counts for
   `poker-bots` and `poker-arena`.
3. Start the push/fold solver: first propose the alternatives for the open design questions in
   section 7 (one short message), wait for the decision, then write the code in small testable pieces,
   following section 2 (prototype and verify in Python first).
4. When the user reports test results, discuss them before moving on. After each milestone, offer an
   updated Progress log and Next step for this README.
