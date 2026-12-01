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
12. **Building and testing in Claude's sandbox (since 2026-11-30).** The sandbox has a Rust toolchain
    but no network, so crates.io dependencies cannot be downloaded. Claude builds a scratch copy of the
    workspace (the user's current files, copied from `D:\poker`) with two local stand-in crates:
    `rand_chacha` (same API, but NOT ChaCha: a splitmix generator) and `rayon` (sequential). Everything
    compiles and every test runs except those pinned to ChaCha's exact output (the deck's golden order).
    Consequences: code reaches the user compiled, clippy- and fmt-clean and tested; arena runs in the
    sandbox are statistically valid but deal DIFFERENT cards from the user's PC, so they are labelled
    "sandbox" and official numbers come from the user's PC. Claude cannot run commands on the user's PC
    (read access only, see section 3): the user runs `cargo` there and Claude reads the output files.

### Delivering code and running computations
13. **Label every code block with its exact path and the action:** new file, replace the whole file,
    or small edit (with exactly where). End with a numbered "run in order" list. History: a paste landed
    twice in `card.rs`, and bot code was pasted over `lib.rs`. Multi-file changes come as a zip with paths
    relative to `D:\poker`. **Set every file's timestamp to the delivery time before zipping:** Cargo
    decides what to rebuild by comparing timestamps, and a zip that keeps old ones leaves a stale binary
    (2026-11-30: `arena_cfr` kept running old code until `cargo clean`).
14. **Heavy computation goes to the user's PC** (Windows, a multi-core CPU that rayon uses fully, an RTX
    2060): give code to run there, with expected runtime, progress output and checkpoints for long jobs.
    The sandbox (2 cores) handles prototypes, tests and arena runs of a few minutes; long training runs go
    to the user's PC.

14b. **Remind the user to commit and push after EVERY code iteration, and suggest the commit message.**
    The user asked for this (they once forgot to commit a whole crate). Give the exact `git add` /
    `git commit -m "..."` / `git push` lines, group commits by topic, and keep messages in the
    imperative ("Add poker-holdem game for MCCFR").
14c. Before handing over code, build and test it in the scratch workspace of item 12, against the user's
    current files (copied from `D:\poker`, not from GitHub, which can lag behind).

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
- Project folder: `D:\poker` (Cargo workspace). GitHub repository: **https://github.com/acbpaul/poker-2026**
  (public since 2026-11-29). **Claude may read it** (for example `git clone` into a scratch folder, to compile
  and test new code against the user's real files) **but must NEVER push or change anything there:** the
  user updates the repository by hand, one commit at a time. What is on GitHub can lag behind the user's
  PC; the user's reports (`git log`, test output) are the truth for what is committed.
- Before every commit: `cargo fmt`, `cargo clippy --workspace`, `cargo test --workspace`.
- `.gitignore` must contain `target/`, `.vs/`, `runs/` (training checkpoints), `arena_*.csv`, `data/equity169.partial`,
  `data/equity169.csv`, `data/pushfold_*.csv`, `poker-usp/` (a local copy of the old project), `preflop*.txt`,
  `root_*.csv`, `depth_split_*.csv`. **Committed data files:** `data/equity169.bin`,
  `data/pushfold_ante_0.00.bin`, `data/pushfold_ante_0.10.bin` (all under 0.5 MB).
- **Claude has read access to `D:\poker`** (since 2026-11-30, through the Claude desktop app; the folder must
  be connected to the chat). Claude lists and copies files (sources, checkpoints, CSVs) into its sandbox, so
  outputs no longer need pasting: the user says "done" and Claude reads the files. Rules that stay in force:
  Claude does NOT write into the repository folder or run git commands unless the user asks in that message;
  changed files are delivered as attachments with exact paths and actions, and the user commits by hand.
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
    ├── poker-arena               # duplicate matches, round robin, CSV; also a program
    │   └── src: lib.rs main.rs contestant.rs duplicate.rs cash.rs stats.rs error.rs
    ├── poker-cfr                 # generic two-player zero-sum CFR toolkit (no dependencies)
    │   └── src: lib.rs rng.rs game.rs cfr.rs mccfr.rs train.rs best_response.rs kuhn.rs leduc.rs
    ├── poker-abstraction         # abstract betting tree, history key modes, hand buckets, draw flags
    │   └── src: lib.rs betting.rs history.rs tree.rs draws.rs buckets.rs
    │            bin/tree_stats.rs bin/show_bucket.rs
    ├── poker-holdem              # heads-up hold'em as a poker_cfr Game; training and inspection programs
    │   └── src: lib.rs utility.rs game.rs checkpoint.rs
    │            bin/bench_mccfr.rs bin/train_holdem.rs bin/inspect_preflop.rs
    └── poker-cfrbot              # CfrBot: a blueprint as a playing bot; its arena programs
        └── src: lib.rs translate.rs blueprint.rs sync.rs bot.rs
                 bin/arena_cfr.rs bin/depth_split.rs
```

Dependencies: `poker-solver` -> `poker-core`; `poker-bots` -> `poker-core`, `poker-solver`;
`poker-arena` -> `poker-core`, `poker-bots`. `poker-cfr` depends on nothing; `poker-abstraction` -> `poker-core`; `poker-holdem` -> `poker-core`, `poker-solver`, `poker-cfr`, `poker-abstraction`; `poker-cfrbot` -> all of the
above plus `poker-bots` and `poker-arena` (the arena library stays free of CfrBot). All crates use only `std` apart from `rand_chacha` (`poker-core`) and `rayon` (`poker-solver`); parallel training uses `std::thread::scope`.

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
- Programs: `build_equity` (about 26 minutes, resumable) and `solve_pushfold` (stacks 1.0 to 30.0 bb, about 15 s per ante).

**poker-bots**: `RandomBot` (seeded), `CallingStation`, `Shover`, `TightAggressive` (Chen preflop score;
shove/fold at <= 10 big blinds; postflop by made-hand category only; folds far too much to shoves),
`chen_score()`, and `PushFoldBot` (+ `PushFoldTables`): uses the solved table in exactly two spots, the
small blind's first decision (everyone before him folded, only the big blind behind) and the big blind
facing an all-in, for effective stacks up to 20 bb (`with_max_stack`); everything else (postflop, limps,
smaller raises, 3+ players, deeper stacks) goes to `TightAggressive`. The two ante tables (0 and 0.1 bb)
are blended linearly by the actual ante/big-blind ratio. Mixed strategies are sampled with a seeded
`SplitMix64`. The tables cover 1 to 30 bb; the default limit is 20 bb and `with_max_stack(30.0)` (the
`push-fold-30` experiment) extends it, although beyond roughly 15-20 bb push/fold is not the real game.

**Push/fold spot fix (2026-11-30):** "the big blind faces a shove" now also covers a deeper opponent's raise that
puts the big blind all-in (calling would put me all-in) while he keeps chips behind. Before, only "the opponent
has 0 chips" counted, so in about half of all tournament shoves (unequal stacks) the bot fell back to
tight-aggressive. Cash was never affected (equal stacks). Regression test:
`a_deeper_small_blinds_shove_that_covers_me_uses_the_table` (fails on the old code).

**poker-arena**: `Contestant` (name + factory building a fresh bot from a seed), `duplicate_pair`,
`round_robin` (parallel with rayon, deterministic), `standings`, `format_report`, `pairs_csv`;
`cash_duplicate` / `cash_round_robin` / `format_cash` / `cash_csv` (results carry their stack depth);
`wilson_interval`, `RunningStats`; `roster_with_push_fold(dir)` (the four baselines plus `push-fold`, limit 20 bb, and `push-fold-30`, limit
30 bb). The program
(`cargo run --release -p poker-arena -- [pairs] [seed] [cash_deals]`, defaults 500, 2026, 5000) runs
tournaments starting with 500, 400 and 200 chips (25, 20 and 10 big blinds; blinds start at 10/20) and
cash hands at 10, 25 and 100 big blinds, and writes `arena_pairs_<chips>.csv` and `arena_cash.csv`.

**poker-cfrbot** (Stage 4, design agreed with the user on 2026-11-30)
- `translate.rs`: pseudo-harmonic action translation (Ganzfried & Sandholm 2013). A real raise is measured as a
  pot fraction (chips added beyond a call / pot after the call) and mapped to one of the abstract RAISES at the
  node (never to a check or call, which would change who acts next); between two sizes A < x < B it maps to A
  with probability ((B - x)(1 + A)) / ((B - A)(1 + x)). Pure functions; the caller supplies the random number.
- `blueprint.rs`: a checkpoint reduced to average strategies plus the run's settings.
- `sync.rs`: rebuilds the abstract betting state before every decision by replaying the observation's action
  list. Real all-in = abstract all-in at any depth; the bot's own actions are replayed as remembered (never
  re-translated); the random numbers of the translation are drawn once per record and cached, so a replay
  reads a raise the same way every time. "Detached" = the abstract hand ended but the real one goes on; the
  only way this happens is an opponent's raise mapped to all-in that was not a real all-in, then a call.
- `bot.rs`: `CfrBot`. Per hand: antes or more than two seats go to the push/fold bot; effective stack at the
  start of the hand <= 10 bb: the push/fold table in its two spots, the blueprint elsewhere (`Uncovered::Blueprint`,
  the default; `TightAggressive` is the old behaviour); deeper than the main blueprint: loud panic; an optional
  shallow blueprint (`with_small_blueprint`, 15 bb, used at or below a switch of 20 bb). Detached: check if
  possible, else call, never fold (user decision: we treated the hand as all-in). Unseen infoset: uniform.
  Own sizes come from the REAL pot and bets (open 3 bb, re-raise 3x, 33%/75% pot, 2.5x), and committing more
  than two-thirds of what is behind becomes all-in, as in the abstract tree. Policies: `Raw` (sample the
  average strategy) or `Threshold(t)` (drop actions below t, renormalise). `CfrStats` (atomic counters shared
  by one contestant's bots): hands, decisions, shallow hands, small-blueprint hands, detached hands and
  decisions, unseen infosets, own raises forced to all-in.
- `bin/arena_cfr.rs`: CfrBot variants (checkpoints x policies x shallow settings x with/without the shallow
  blueprint) against the six existing bots, each other and a copy of itself, in 25 bb duplicate cash and
  500-chip duplicate tournaments. Every matchup uses the same seeds (common random numbers), and
  `arena_cfr_pairs.csv` (one row per pair) allows PAIRED comparisons of two variants against the same
  opponent, which are several times more precise than comparing two intervals.
- `bin/depth_split.rs`: plays duplicate 500-chip tournaments and records every hand (effective stack, level,
  hero's chip result) to `depth_split_<hero>.csv`, to see at which depth a bot wins or loses chips.
- `poker-holdem/src/bin/inspect_preflop.rs --regrets-csv`: per hand class at the small blind's first decision,
  the average strategy and each action's average ADVANTAGE in bb (cumulative regret / updates; at this node
  updates = visits / 2 exactly because both traversals share the deal), and the gap between the best and
  second-best action.

**Test status:** user-verified on 2026-11-30 (pasted output): `poker-core` 72 passed + 5 ignored;
`poker-bots` 18 (before the fix); `poker-arena` 15; `poker-cfr` 15; `poker-abstraction` 34; `poker-holdem` 13;
`poker-solver` 21 passed + 4 ignored (the published-anchor check, the preflop Monte Carlo comparison, the
full orbit counts and the built-table integrity check). Since then `poker-bots` 19 and `poker-cfrbot` 24
(verified in Claude's sandbox build; the user ran `cargo clean` + `cargo test --workspace` without pasting
the counts). **Re-run `cargo test --workspace` at the start of the next session.**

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
10. **Step B: the 20-30 bb band.** The push/fold table was re-solved out to 30 bb (291 depths, 14.6 s per
    ante, worst exploitability 1.89e-6 bb/hand for both antes; everything up to 20 bb is identical to before)
    and a second contestant `push-fold-30` joined the arena next to `push-fold`; cash now also at 25 bb.
    The regression and exact-zero predictions all held. Results are in section 6.
11. **Decision (user):** the current bots are good enough as yardsticks (`push-fold`, limit 20 bb, stays the
    default; `push-fold-30` stays as an experiment). Next: take the long road, a postflop abstraction and a
    CFR bot to be tested in the arena against the existing bots. Design discussion first.
12. **Design of the CFR bot settled (user-approved):** hybrid card abstraction, action menu, depth bands,
    pluggable utility, success criteria (all in section 8). The user's own additions: texture features
    from bucket movement between streets, one blueprint per depth band.
13. **Stage 1 delivered: `poker-cfr`** (generic `Game` trait; vanilla CFR, CFR+, external-sampling MCCFR;
    exact best-response exploitability; Kuhn and Leduc). Prototyped in Python first. Findings: Kuhn value
    -1/18 and exploitability 0 for the known equilibrium family; 12 and 288 infosets. **Lesson:** regrets
    must be applied after a whole traversal pass, not in place; the in-place version made CFR+ look
    slower than vanilla (my bug). Leduc exploitability (Python, fixed): vanilla 0.137 at 400 iterations,
    CFR+ 0.00076 at 800, MCCFR-ES about 0.05 at 300,000. Decision: CFR+ is the full-traversal reference,
    external-sampling MCCFR the solver for poker. Rust tests: 10 in `poker-cfr` (verified by Claude in its
    sandbox; the user's count is still to be confirmed).
14. **Stage 2a, betting tree (`poker-abstraction`).** Integer units (100 per big blind), equal starting
    stacks, player 0 = small blind/button. Menu as designed; user confirmed four interpretation rules (a limp
    gives the big blind the option to raise to 3 bb, counting as raise 1; the two-thirds rule uses the stack
    behind before the action; facing an all-in only fold/call; "last aggressor" = last bettor on any earlier
    street). **History key modes** (a switch, `HistoryMode`): `Full`, `PotAndAggressor` (default), `PotOnly`.
    `StreetOnly` was dropped: merging across pot sizes gives one infoset different legal actions. Counts
    (buckets 169/64/64/32): 25 bb Full 87,404 / PotAndAggressor 49,516 / PotOnly 27,372; 100 bb 227,948 /
    92,524 / 48,876. Memory is NOT the constraint; the number of visits per infoset is.
15. **Stage 2b, buckets (`poker-abstraction`).** Percentile of the hand among ALL pairs of cards not on the
    board (1,176 / 1,128 / 1,081 holdings on flop / turn / river; hero's cards are not removed, so one sorted
    list per board serves both players), ties at mid-rank, equal-width tiers; draw flags (flush, straight;
    at least one hole card must take part; no draw if already at or above the draw's category; gutshots
    count; wheel handled; none on the river). Bucket = tier x 4 + draw on flop/turn, tier on river,
    `HandClass` index preflop. Verified against the user's real `fast::evaluate` (34 tests).
16. **Stage 2c, the game (`poker-holdem`).** All nine cards dealt at the root (one chance node, sampled with
    `Game::sample_chance`); later streets only reveal. Infoset key = (bucket, betting key). Utility is a
    trait (`ChipUtility`, big blinds). First benchmark on the user's PC (i7-10750H): 1,920 it/s on one
    thread, identical infoset counts to the sandbox (determinism across machines confirmed). Profile:
    `BoardStrengths::new` (~60 us flop, ~35 us turn/river) dominates the iteration.
17. **Stage 3, parallel training (`poker-cfr::train`, `poker-holdem` binaries).** Decisions: (A) both
    traversals of an iteration share the opening deal (Leduc exploitability 0.0486 shared vs 0.0517 not
    shared at 320k iterations: no harm); workers read the shared table and keep only their own increments
    (copying a 50k-entry table cost as much as 50 iterations); epochs with a deterministic merge in logical
    worker order, so a result depends on (logical workers, epoch length, seed) and NEVER on thread count;
    resuming is bit-identical to never stopping (verified byte for byte). **Measured cost of staleness
    (Leduc, the worst case: 288 infosets visited constantly), exploitability at 12.8M iterations:
    sequential 0.0076; 16 workers x 20 iterations per epoch 0.0119; x 100 0.0228; x 500 0.0552.** Epoch size
    therefore matters; defaults are 24 workers x 50 iterations. Whether poker (many sparsely visited infosets)
    suffers less is untested; judge by arena (compare `--epoch-iters` settings and checkpoints).
    Programs: `train_holdem` (checkpoints every 10 min to `latest.bin`, snapshots `ckpt_<iterations>.bin`,
    progress line every 10 s with infosets and rarely-visited counts, STOP file, resume by rerunning),
    `inspect_preflop` (action frequencies per node; `--all` for every hand class).
18. **First long training run (25 bb, PotAndAggressor, 24 workers x 50 iterations, seed 2026).** 200,000,400
    iterations in 12h05m on the i7-10750H (average 4,597 it/s; 6,242 it/s in an 8-minute test, so laptop
    throttling cost about 26% over 12 hours). 49,500 infosets; only 511 (1.0%) visited fewer than 100 times
    and 2,303 (4.6%) fewer than 1,000 (at 3M iterations: 3,772 and 17,260). Files: `runs/b25potagg/` (the
    underscore was lost by an argument-parser bug in `train_holdem`, since fixed: the parser stripped `_`
    from every value, paths included), `latest.bin` plus snapshots `ckpt_<iterations>.bin` every 10M.
    Preflop summary (`inspect_preflop`, frequencies over all 1326 combos), 3M vs 200M iterations:
    | node | action | 3M | 200M |
    |---|---|---|---|
    | small blind, first action | fold / limp / raise to 3 bb / all-in | 9.7 / 66.2 / 20.6 / 3.5 % | 2.5 / 83.2 / 13.8 / 0.5 % |
    | big blind after a limp | check / raise to 3 bb / all-in | 61.9 / 18.6 / 19.5 % | 64.0 / 19.9 / 16.1 % |
    | big blind facing the 3 bb open | fold / call / raise to 9 bb / all-in | 49.3 / 27.1 / 7.7 / 15.8 % | 48.6 / 31.1 / 5.9 / 14.5 % |
    Reading (see the analysis below): the big blind nodes barely moved between 3M and 200M iterations
    (at most 4 points), while the small blind's first decision kept drifting toward limping (17 points).
19. **Convergence checks of the first blueprint (section 6b).** The small blind's root settles by about
    120M iterations (130M-200M: no action moves more than 0.2 points). Per hand class the table has odd
    patterns (22 shoves while 33-99 limp; A6o raises 75% but ATo 4%); between 100M and 200M, 43 of 169
    classes moved 5+ points (Q9o limp 0.94 -> 0.47). The regret check showed these are near-indifferent
    choices: 52 classes (502 of 1326 combos) have a best-vs-second gap under 0.01 bb, while the decisions
    that matter cost a lot (folding AA about 5.6 bb). Explanation: plain regret matching oscillates between
    near-equal actions, and the uniform average records the oscillation. Not a bug.
20. **Stage 4: `CfrBot` (crate `poker-cfrbot`).** User decisions: own crate; pseudo-harmonic translation, raises
    only to raises; detached hands check/call and never fold, with a counter, and re-sync only if the detached
    rate exceeded 1% of hands against any bot (it did only against random: 3.5-5.7% of hands; under 0.4%
    against every other bot; 0 against the shover, the calling station and itself); the abstract state stays
    at the blueprint's 25 bb for lookups while own sizes come from the real pot; both policies (raw and
    thresholded at 10%) measured. The re-sync was NOT built: the rule was triggered by random only; pending
    a decision whether to keep the rule as stated.
21. **First arena evaluation (sandbox, 500 pairs, 5000 deals; section 6c).** All CfrBot variants beat every bot
    in 25 bb cash with intervals clear of zero; raw vs thresholded: no difference (+0.8 +- 7.4 bb/100 head to
    head); 10M vs 200M: no difference; self-play about 50%. Tournaments: clear wins except against the shover
    (52-53%, intervals including 50%).
22. **Depth split (sandbox, 10,000 tournaments vs the shover).** Tournaments starting at 25 bb are mostly a
    10-25 bb game (blinds rise about every 12-14 hands at Regular speed; at level 3 equal stacks are 12.5 bb).
    CfrBot's deficit against the shover was entirely as SMALL blind, worst at 10-15 bb (-0.51 +- 0.15 bb/hand):
    the blueprint limps 83% and, facing the shover's all-in after a limp, calls only 20.6%. Against a player
    who shoves every hand, calling with equity above (S - 1) / (2S) against a random hand gains chips (56% of
    hands at 25 bb, 65% at 12 bb; approximation without card removal); the blueprint calls 21-37%. An
    equilibrium does not exploit; the depth gap makes it worse. As big blind CfrBot beat push-fold-30.
23. **Bug found in `PushFoldBot` (fixed, see the module summary).** Re-run of the main arena on the user's PC:
    every cash row identical (expected), tournament rows changed (section 6). Partly explains the open puzzle.
24. **Option A, shallow routing (sandbox, paired, 2000 pairs).** Handing over to push/fold at 15 bb instead of
    10 bb, and letting the blueprint play the spots the table does not cover, gained against the shover,
    random and tight-aggressive.
25. **Option B, second blueprint at 15 bb** (`runs/b15potagg`, 30M iterations, 33,105 infosets) used at or
    below 20 bb. User's PC, 10,000 pairs per matchup, paired differences against the original setting
    (push/fold to 10 bb, 25 bb blueprint only) in win-rate points +- 2 SE:
    | setting | random | calling-st. | shover | tight-agg. | push-fold | push-fold-30 |
    |---|---|---|---|---|---|---|
    | push/fold to 10 bb + 15 bb blueprint | +2.6 +- 0.5 | -0.9 +- 0.5 | +1.8 +- 0.4 | +1.4 +- 0.6 | +0.7 +- 0.6 | +0.7 +- 0.5 |
    | push/fold to 15 bb + 15 bb blueprint | +2.9 +- 0.6 | -0.9 +- 0.5 | +2.5 +- 0.4 | +2.6 +- 0.6 | -0.8 +- 0.6 | -0.5 +- 0.5 |
    Head to head the two are even (49.8% [49.1, 50.5]). **Decision (2026-12-01): push/fold to 10 bb + 15 bb
    blueprint is the default** (each band played by the solver trained for it; better against the two
    solver-based opponents, in line with consistency over exploitability). The 15 bb hand-over wins more
    against bots that make clear mistakes. In code: `CfrBot` defaults to `Uncovered::Blueprint` with the
    10 bb limit; the 15 bb blueprint is passed with `--small runs\b15potagg\latest.bin` (switch 20 bb).
26. **Lessons.** A zip that keeps old file timestamps fools Cargo's rebuild check (item 13). With about 1-point
    effects, 2000 pairs cannot separate variants; 10,000 pairs plus PAIRED comparisons can.

## 6. Arena results (500 pairs per matchup, 5000 cash deals, seed 2026)

**Correction (2026-11-30): the push/fold spot fix changes every TOURNAMENT row that involves `push-fold` or
`push-fold-30`.** Cash rows are unchanged (equal stacks: the bug never triggered), and so are rows between the
other four bots. Re-run on the user's PC after the fix, win rate of the push/fold bot (95% interval):

| start | opponent | push-fold before -> after | push-fold-30 before -> after |
|---|---|---|---|
| 25 bb | shover | 44.9 -> 47.5 [44.4, 50.6] | 56.8 -> 59.3 [56.2, 62.3] |
| 25 bb | random | 46.7 -> 49.3 | 56.8 -> 57.4 |
| 25 bb | tight-aggressive | 61.4 -> 57.9 | 58.0 -> 55.9 |
| 25 bb | calling-station | 71.2 -> 71.2 | 62.6 -> 62.6 |
| 20 bb | shover | 53.4 -> 55.3 [52.2, 58.4] | -> 57.8 |
| 10 bb | shover | 48.6 -> 51.6 [48.5, 54.7] | -> 55.1 |

Standings after the fix (share of all games won): 25 bb: push-fold-30 56.6, push-fold 55.7, shover 54.4,
random 52.0, tight-aggressive 43.8, calling-station 37.6. 20 bb: push-fold-30 57.4, push-fold 56.1, shover 53.5,
random 50.4, tight-aggressive 42.8, calling-station 39.8. 10 bb: push-fold-30 55.1, push-fold 54.9, shover 52.5,
random 47.5, calling-station 46.1, tight-aggressive 43.9. The tables below are the ORIGINAL (pre-fix) run and
are kept for the record.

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

**Step B (6 bots; every line among the first five bots is identical to the earlier run).** Push-fold (limit
20 bb; at 25 bb it IS tight-aggressive) against push-fold-30 (limit 30 bb), at 25 bb:

| opponent | tournament win rate, push-fold / push-fold-30 | cash bb/100, push-fold / push-fold-30 |
|---|---|---|
| shover | 44.9% / 56.8% | -53.6 / +82.7 |
| random | 46.7% / 56.8% | -38.3 / +43.0 |
| tight-aggressive | 61.4% / 58.0% | 0.0 / -12.3 +- 3.7 |
| calling-station | 71.2% / 62.6% | +141.1 / +161.4 |

Head to head at 25 bb: push-fold vs push-fold-30 is 52.2% [49.1, 55.3] in tournaments and +9.1 +- 4.2
bb/100 in cash. Tournament standings at 25 bb (6 bots): push-fold-30 56.4, shover 55.4, push-fold 55.3,
random 52.7, tight-aggressive 42.6, calling-station 37.6 (the top three are statistically
indistinguishable). At 20 and 10 bb the two push-fold bots are even (50.3% and 50.1%; cash at 10 bb
-0.0 +- 0.4). Small blind value in the push/fold game (no ante): -0.045 (10 bb), -0.183 (20), -0.229 (25),
-0.269 (30) bb/hand.

### What the results taught us
- **Fact:** the arena agrees with independent theory (see item 6 of the log) and the 500-chip tournament
  section reproduced exactly when re-run (determinism).
- **Measurement / explanation (supported):** the shover wins tournaments that start at 25 bb because the
  format favours it, not because shoving is strong in general: against this tight-aggressive bot shoving
  is profitable only below about 35 big blinds; at 100 bb it loses heavily.
- **Measurement (supported by the 20 bb test):** at 25 bb push-fold falls behind because for stacks above
  20 bb it IS the tight-aggressive bot (no solved strategy there), and tight-aggressive folds far too much
  to shoves. Starting at 20 bb, push-fold beats the shover.
- **Update (2026-11-30):** part of the puzzle below was the push/fold spot bug (tournaments have unequal stacks,
  cash does not). After the fix push-fold wins 51.6% [48.5, 54.7] against the shover in 10 bb tournaments, still
  short of the ~55% estimate, so the tournament-equity hypothesis remains open for the rest.
- **Open puzzle (hypothesis, untested):** at 10 bb push-fold wins cash by a wide margin (+32.5 bb/100
  against the shover, about 0.33 bb per hand) but does NOT beat the shover or random in 10 bb tournaments.
  A back-of-envelope estimate (0.33 bb/hand x about 3.2 hands / 20 bb in play) suggests about 55%, so the
  observed 48.6% is clearly lower. Leading hypothesis: the table maximizes **chips**, a tournament rewards
  **winning every chip**, and with blinds eating about 7% of the chips per hand a chip is not worth the same
  at every stack size. The planned test is the tournament-equity solver (deferred option A below).
- **Measurement (step B, hypothesis confirmed):** the 25 bb deficit was the fallback. Push-fold-30 beats the
  shover in 25 bb tournaments (56.8%, against 44.9% for push-fold) and in cash (+82.7 bb/100, against -53.6).
- **Measurement and inference:** extending the range is not a free improvement. Push-fold-30 loses to
  tight-aggressive (-12.3 +- 3.7 bb/100) and to push-fold (-9.1 +- 4.2) in cash at 25 bb. Inference: in the
  push/fold-only game the small blind's value falls with depth (see above), i.e. the options the game
  forbids gain value; beyond roughly 15-20 bb the table is not the real game. `push-fold` (20 bb) stays the
  default.
- **Hypothesis (untested):** cash and tournament results diverge at two depths (10 bb against the shover and
  random; 25 bb against the calling station, where push-fold-30 makes more chips per hand than push-fold but
  wins fewer tournaments). All-in play adds variance, and the chance of winning every chip depends on the
  edge relative to the variance. Test: deferred option A.

## 6b. First blueprint: analysis and hypotheses (facts first, then guesses)

**Facts (measured):**
- The small blind limps 83% of its hands at 25 bb and raises to 3 bb only 13.8%; it almost never folds (2.5%)
  or shoves (0.5%). The big blind folds 48.6% of its hands against a 3 bb open.
- The big blind nodes were nearly the same at 3M and 200M iterations; the small blind root moved by 17
  points between those two checkpoints. We have only these two points, so we do NOT yet know whether the
  small blind root is still moving at 200M. The ten-million-step snapshots exist and give the whole curve.
- Infoset coverage is no longer the problem (1.0% of infosets under 100 visits).

**What these facts do NOT show:** that the strategy is good or bad. Preflop frequencies in an abstraction are
not comparable with published full-game solutions: the menu here has ONE open size (3 bb), one re-raise
(9 bb) and the shove, so a different frequency mix is expected. Exploitability cannot be computed exactly for
this game (the deal cannot be enumerated), so the arena is the only objective judge.

**Hypotheses (untested), with the test that separates them:**
- H1. Limping is a genuine feature of the equilibrium of THIS action menu (a 3 bb open is expensive when the
  big blind answers with 9 bb or a shove). Test: per-hand-class table (`inspect_preflop --all`): sensible
  ordering (strong hands raise, trash limps or folds, nothing absurd like folding aces) supports H1.
- H2. The small blind root has not converged, or the stale-table effect (epoch of 1,200 iterations) distorts
  it. Test: the snapshot trajectory of the root frequencies; and a short comparison run with
  `--epoch-iters 10` (smaller staleness) against the default at equal iterations.
- H3. An abstraction artifact (only 169 preflop classes with no stack-specific play, 16 postflop tiers).
  Test: arena results against the existing bots, especially the shover and the push/fold bots.
- H4. A bug that biases toward limping (the tests cover payoffs, hidden information and legal actions, not
  strategy quality). Test: the self-play 50/50 check and the arena; a hand-class table with a clearly wrong
  entry would point to a bug.
- Do not conclude anything about "tight vs loose per depth" yet: that hypothesis needs several blueprints.

**Update (2026-11-30): what the checks showed.**
- H2 (non-convergence): the root total settles by about 120M iterations; per hand class some mixes keep moving
  (43 classes moved 5+ points between 100M and 200M), but only where actions are nearly equal in value
  (regret check, progress log item 19). The 10M and 200M snapshots also play equally well in the arena.
- H1 (limping is a feature of this menu) and H4 (bug): the hand-class table is sensible where it matters
  (premiums raise or trap, trash folds); the odd entries are near-indifferent choices. Self-play is about 50%.
  No evidence of a bug.
- H3 (abstraction): the arena shows a strong bot at 25 bb; the weak spot is depth (one 25 bb strategy played at
  10-20 bb), addressed by the 15 bb blueprint.

## 6c. CfrBot in the arena

**Sandbox run (stand-in decks, 500 pairs, 5000 deals), 200M checkpoint, raw policy, original shallow setting:**

| opponent | tournament win % [95%] | cash bb/100 +- 2 SE |
|---|---|---|
| random | 55.7 [52.6, 58.8] | +50.3 +- 17.4 |
| calling-station | 62.1 [59.1, 65.1] | +120.9 +- 16.1 |
| shover | 52.4 [49.3, 55.5] | +33.8 +- 19.6 |
| tight-aggressive | 69.6 [66.7, 72.4] | +20.6 +- 9.5 |
| push-fold | 57.1 [54.0, 60.1] | +20.6 +- 9.5 |
| push-fold-30 | 56.1 [53.0, 59.2] | +23.2 +- 10.6 |

(Pre-fix push/fold bots. Cash is unaffected by the shallow settings, the 15 bb blueprint and the fix.)

**User's PC, after the fix, 10,000 pairs (20,000 games) per matchup, tournaments only:**

| variant | random | calling-st. | shover | tight-agg. | push-fold | push-fold-30 |
|---|---|---|---|---|---|---|
| push/fold to 10 bb (original) | 56.6 | 63.1 | 52.0 | 64.0 | 55.3 | 54.8 |
| **push/fold to 10 bb + 15 bb blueprint (default)** | 59.2 | 62.3 | 53.9 | 65.4 | 55.9 | 55.5 |
| push/fold to 15 bb | 58.0 | 62.5 | 53.6 | 65.2 | 54.4 | 54.2 |
| push/fold to 15 bb + 15 bb blueprint | 59.5 | 62.2 | 54.5 | 66.5 | 54.5 | 54.3 |

Intervals are about +-0.7 points. Self-play 49.6-49.8%; variants against each other 48.9-50.4%.

**Success criteria (section 8):** beats every bot in 25 bb cash: met. Beats every bot in 500-chip tournaments:
met at 20,000 games (the closest, the shover, 53.9% [53.2, 54.6] for the default). About 50% against itself:
met. Later checkpoints beat earlier ones: NOT met; the 25 bb blueprint had converged by about 10M iterations
(10M vs 200M head to head 49.4% in tournaments, -6.1 +- 8.7 bb/100 in cash). Reproducible from seeds: yes.
Still open: push-fold-30 beats the shover more clearly (59.3% after the fix) than CfrBot does; the remaining
gap looks like exploitation (an equilibrium does not adjust to a bot that shoves every hand), i.e. the
deferred opponent-modeling layer, not depth.

## 7. Evaluating strategies ("consistency")

Head-to-head play is noisy and non-transitive, so:
- **Duplicate play** everywhere (done). AIVAT-style correction is a later option.
- A fixed pool of **baseline bots** (done: random, calling-station, shover, tight-aggressive, push-fold, push-fold-30).
- **Confidence intervals** and results across many seeds; report tournament win rates AND cash bb/100
  (they can disagree: format effects, see section 6).
- **Sanity checks**, e.g. a stronger hand is never played less aggressively than a weaker one in the same spot.
- In small games (Kuhn, Leduc, push/fold) use known values and exploitability to validate solvers.
- Validate the arena itself with theory-based predictions for new bots, as done for the shover.

## 8. Roadmap and next steps

### Done: Stages 4 and 5 (CfrBot and its arena evaluation); see progress log items 19-26 and section 6c
Still open from them: whether to keep the "re-sync if detached > 1% against any bot" rule (only random triggers
it); compare history modes (`Full`, `PotOnly`) and epoch sizes by arena; the texture-movement ablation (names
provisional: Surge/Hold/Fade, Ours/Theirs/Shared/Quiet); a 100 bb blueprint for deep cash; opponent modeling
stays a separate layer outside the infoset key (see "Later").

### NEXT STEP: three players (design discussion first; nothing decided yet)
**User proposal (2026-12-01):** a 3-handed CfrBot for cash and 500-chip (25 bb) tournaments, "trained against
every combination of the default bots" (CfrBot plus two of random, calling-station, shover, tight-aggressive,
push-fold, push-fold-30), good in both formats; when one opponent is eliminated it switches to the heads-up
CfrBot already trained.

**Facts that shape it:**
- `poker-cfr` is two-player zero-sum (`utility` is player 0's payoff, player 1 gets the negative), and the
  abstract betting tree is heads-up only (`to_act = 1 - p`, player 0 = small blind). Both need generalizing.
  The engine, observation and tournament layers already support 2 to 6 seats. The arena is heads-up only;
  3-handed duplicate needs seat permutations (6 per deal for 3 distinct bots).
- CFR's equilibrium guarantee holds only for two-player zero-sum games. External-sampling MCCFR still runs
  for 3+ players and has produced strong bots in practice (Pluribus, 2019), so evidence comes from the arena.
- Switching to the heads-up CfrBot when two players remain is natural (it exists and is evaluated).

**Open decisions (to settle before code):**
1. Training target. Self-play blueprint (Claude's recommendation: one strategy, no knowledge of the
   opponents, consistent with the project's goal) versus training against fixed combinations of the default
   bots (a best response per combination: exploitative, overfits to these bots, a different strategy per
   combination, and in play the bot would have to know which bots it faces). The bot combinations are the
   natural EVALUATION set either way.
2. Depths: tournaments start at 25 bb; which depth for 3-handed cash.
3. Menu size: 3-handed trees grow fast; measure infoset counts with a 3-player `tree_stats` before choosing
   (likely fewer raise sizes or a lower raise cap than heads-up).
4. Short stacks 3-handed: there is no 3-player push/fold solver; what plays at <= 10 bb.
5. Utility for tournaments: chips (as now) or tournament value (three finishing places; deferred option A).

**Validation plan once decided:** generalize `poker-cfr` to N players and validate on 3-player Kuhn (known
equilibrium family, Szafron, Gibson & Sturtevant 2013) and 3-player Leduc with NashConv (the sum of every
player's best-response gain, exact and cheap in small games); then the 3-handed tree, game and training; then
the 3-seat arena; then the bot with its heads-up hand-off.

**Card abstraction (hybrid, "option 3").** Bucket = strength tier x draw flag. Strength tier = percentile of
the hand among all possible hands on the current board. Draw flag = flush draw / straight draw / both /
none. Starting sizes (to tune): preflop 169 classes; flop and turn 16 tiers x 4 draw states = 64 buckets;
river 32 tiers (no draws). Infoset = current street's bucket + betting history (imperfect recall).

**Texture features (ablation after the base version).** Two movements between streets:
- *Own movement* (private): own percentile vs the previous street, up / same / down; "moved" = change of
  about 0.15 or more.
- *Population movement* (public): share of all possible hands whose percentile moved because of the new
  card; split at its median over random boards (calibrate from data).
Combined into four texture classes: favors us, favors the opponent, both, none. On the river the same applies
from the turn tier to the final 32-tier strength. Names (PROVISIONAL, proposed by Claude, not yet confirmed
by the user): own = Surge / Hold / Fade; texture classes = Ours / Theirs / Shared / Quiet.

**Action menu.** Preflop: the small blind folds, limps, raises to 3 bb or shoves; at most three raises
(re-raise to 3x the raise, about 9 bb, then raise-shove; the last raise is all-in). Postflop: check/call,
bets of 33% and 75% of the pot, all-in; at most three bets per street (the third is all-in); raise to 2.5x
the bet; any size committing more than about two-thirds of the remaining stack becomes all-in; sizes
clamped to the engine's legal range; duplicate sizes merged; real actions mapped to the nearest abstract
size in pot-fraction terms.

**Depth bands (user decision): one blueprint per band**: <= 10 bb, 10-25, 25-50, 50+. **Status (2026-12-01):**
heads-up uses push/fold at <= 10 bb, a 15 bb blueprint for (10, 20] and the 25 bb blueprint for (20, 25]. Representative training
depth per band is still open; the first blueprint is 25 bb, no ante (the arena targets are 25 bb cash and
500-chip tournaments, where the effective stack never exceeds 25 bb). Band edges are closed at the top: (0, 10], (10, 25], (25, 50], (50, inf). Open: what depth the 50+ blueprint trains at (100 bb is the natural choice), how a real stack is mapped
to a blueprint.
User hypothesis to TEST, not assume: shorter bands play more permissively and 50+ closer to
tight-aggressive. Claude's counter-hypothesis: heads-up equilibrium strategies get wider, not tighter, with
depth in many spots, and the existing tight-aggressive bot loses to push-fold in tournaments. Measure
VPIP/PFR/aggression per blueprint and compare.

**Utility.** The terminal utility is a method of the game, so it is pluggable: chips now, tournament
win-probability value later (deferred option A).

**Success criteria (fixed in advance).** In 25 bb cash and 500-chip tournaments the bot beats every other
bot significantly (intervals clear of zero) and plays about 50/50 against itself (within the confidence
interval; mainly a bug detector). Later checkpoints beat earlier ones. Everything reproducible from seeds.

### Deferred option A: tournament-equity push/fold (tests the cash-vs-tournament hypothesis)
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

### Deferred option C: richer preflop game for 20-40 bb
Let the small blind fold, limp, raise small or shove and the big blind respond (call, re-shove, fold), with
the postflop part approximated by a realized-equity factor; a principled replacement for the
tight-aggressive fallback in the band where push/fold is not the real game. Risk: it rests on the
equity-realization assumption, which the arena would have to validate. Largely superseded by the postflop
CFR bot above.

### Later
- Optional detour: upgrade `TightAggressive` with draw-aware logic for a stronger arena opponent.
- 3-player, then 4-player strategies (arena needs seat rotations across permutations).
- Deep CFR (decide the framework then; RTX 2060 Mobile, 6 GB).
- Opponent modeling on top of the sound base strategy (user idea): bucket the opponent from his observed
  actions, keep a counter-strategy per bucket, detect behavior changes and re-evaluate the bucket from time
  to time. Design cautions: this trades against the stated goal of consistency over exploitability, so it
  needs bounded, evidence-gated deviations from the blueprint (safe exploitation) and an arena test against
  bots that switch style mid-match (shover, calling-station, tight-aggressive).
- Optional: optimize the fast evaluator if profiling demands it; add `criterion` benchmarks.

## 9. Useful commands

```powershell
cargo fmt
cargo clippy --workspace
cargo test --workspace                                              # default (fast) tests
cargo test --release -p poker-core -- --ignored                     # exhaustive evaluator proofs (minutes)
cargo run --release -p poker-solver --bin build_equity              # equity table (~26 min, resumable)
cargo run --release -p poker-solver --bin solve_pushfold            # push/fold tables, 1-30 bb (~30 s)
cargo test --release -p poker-solver published -- --ignored --nocapture   # published-chart anchors
cargo run --release -p poker-arena -- 500 2026 5000                 # arena: pairs, seed, cash deals
cargo run --release -p poker-holdem --bin train_holdem -- --stack 15 --iterations 30000000 --out runs\b15potagg
cargo run --release -p poker-holdem --bin inspect_preflop -- runs\b25potagg\latest.bin --regrets-csv > root_regrets.csv
# CfrBot (default setting) vs every bot, each other and itself; add --shallow / --pairs as needed
cargo run --release -p poker-cfrbot --bin arena_cfr -- --no-threshold --small runs\b15potagg\latest.bin 200M=runs\b25potagg\latest.bin
cargo run --release -p poker-cfrbot --bin depth_split -- 200M=runs\b25potagg\latest.bin --pairs 5000 --opponents shover
```

## 10. How to resume (Claude, read this)

1. Read this README fully. Do not rewrite finished modules; extend them.
2. Ask the user to run `git log --oneline`, `git status` and `cargo test --workspace` (paste them, or
   redirect them to files in `D:\poker` that Claude reads when the folder is connected). Confirm that the
   push/fold fix, `poker-cfrbot` and the README are committed, and the test counts in section 4.
3. The next step is **three players** (section 8, "NEXT STEP"): settle the five open decisions with the user
   first (alternatives, trade-offs, recommendation), then write the code in small testable pieces, following
   section 2 (prototype and verify in Python first where it makes sense; hand heavy computations to the
   user's PC as code to run).
4. When the user reports results, discuss them before moving on, label facts vs hypotheses, and after
   each milestone offer an updated Progress log and Next step for this README.
