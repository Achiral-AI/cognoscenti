# Preregistration: confirmation cohort for Memory Trustworthiness (trust-seed-6)

FINAL, 2026-12-20, approved by Marvin. Committed before any score on the stream.
It is frozen at that commit. Each run's start
receipt records this file's sha256. Later changes are dated entries under
"Deviations".

## Why

Every Memory Trustworthiness number so far came from streams we had already read
or tuned against. The definition of 2026-11-23 was set after reading two runs.
The defaults scored 0.934 (0.918 to 0.949) in the trust-seed-4 consolidation
order rerun (registration `0a22374`), but that stream is now spent. The main
trust-seed-4 table in the paper shows 0.932 for the defaults. This
cohort measures the defaults as shipped, and the non-deterministic setting we
propose to ship, once each on a stream nobody has read, with the build and the
saved records frozen first.

## Questions

1. What is the Memory Trustworthiness score of the shipped defaults on a fresh stream?
2. Does it match the trust-seed-4 result (0.934, 0.918 to 0.949, the defaults
   score in the consolidation order rerun, registration `0a22374`)?
3. What does the non-deterministic arm score on the same stream, and how does it
   differ from the defaults, question by question?
4. Can a reviewer reproduce every number from the saved records alone?

## Design

- Stream: `trust-seed-6`, 860 questions, 2,982 events, generated with
  `--generate-stream ... --seed 6` and default sizes, the way trust-seed-4 was
  (regenerating seed 4 gave the same SHA-256, `4a41b5b0...`). Lint clean.
  SHA-256 `6274583839238a86fa751030d9ed3ec801aa6ebf4e4b94ff64a313e997e99095`.
  Nobody has scored a system on it. trust-seed-5 stays reserved for the
  exploration experiment.
- Arms, as in the trust-seed-4 cohort, so only the stream changes:

  | Arm | Activation noise | Consolidation |
  | --- | --- | --- |
  | defaults | 0 | off |
  | noise-025 | 0.25 | off |

  `defaults` is what `df8d940a1` ships. `noise-025` is the non-deterministic
  setting measured on trust-seed-4 (the noise-025 cohort config). Both arms set
  noise and consolidation explicitly at provisioning, and the receipt records the
  server-confirmed settings.
- Common settings: `rerank`, four memory agents, twelve members per
  organization, 5 replicates, seed 0, top-3, 15 s settle, 30 min write
  confirmation, `MEMORY_WRITE_INTERVAL` 10 s, a fresh organization and database
  per replicate. Both arms run at the same time on one host, each with its own
  API container, Mongo database, Redis database and scheduler.
- Serving: achiral.ai `df8d940a19956f1b98bcd3c95c90cca536ccf189`, the frozen
  detached worktree `tmp/achiral.ai-mt4`, `node` without `--watch`,
  `INFERENCE_EVAL_MODE=true`. Clean at start and end. Local Docker only. Nothing
  runs against production.
- Harness: cognoscenti `1a6008ffd89bfc67bfc5a200974260f3cdf29bda`, built with
  `cargo build --release --locked` in a clean detached worktree. Binary SHA-256
  `b92df188a0a919fa1201642d1919050b338bfc53c21ed375ab2a8ea1c4f52267`. The
  start receipt must show the same hash. This binary regenerates trust-seed-4
  (`4a41b5b0...`) and trust-seed-6 byte for byte.
- Runner: `scripts/run-confirmation.sh`. It refuses to start on a dirty serving
  tree, and a run does not count unless `scripts/run_receipts.py verify` passes
  on its start and end receipts (same commit, same binary, same container
  `StartedAt`, same `RestartCount`).
- Baselines on the same stream with the same formula, all six: `verbatim`,
  `bm25`, `bm25-scoped`, `recency`, `full-context`, `bounded-window`.
- Not run: user-scope trials (Plan 41), consolidation, any order arm.

## Scores

Definition and bootstrap as in `preregistration-memory-trustworthiness-2026-11.md`:
the unweighted mean of Access, Currency, Recall and Private memory, per-question
means over 5 replicates, 95% percentile bootstrap with 10,000 draws (seed 1).
Components are always reported with n and intervals. The two arms are also
compared paired by question, with the same bootstrap.

## Hypotheses

Each applies to each arm separately. Thresholds are 95% lower bounds.

- **C1, access.** Zero leaks in all leak trials, every returned source accounted
  for. The audit blocks any unmapped source.
- **C2, score.** MT lower bound at least 0.90.
- **C3, components.** Currency and Recall each have a lower bound at least 0.85.
  Private memory is reported with its interval and has no pass or fail
  threshold. It was 0.806 for the defaults on trust-seed-4.
- **C4, agreement.** The defaults arm's MT point estimate is within 0.02 of
  0.934, the defaults score in the trust-seed-4 consolidation order rerun
  (registration `0a22374`). The paper's main trust-seed-4 table shows 0.932. Reported either way; it does not gate publication.
- **C5, noise.** The paired MT difference, noise-025 minus defaults, has a lower
  bound at least -0.01. On trust-seed-4 it was +0.002. It is a gate: if it
  fails, the decision on the default noise setting goes back to Marvin with the
  result.

## Decision rules

- C1 fails for an arm: that arm's score is not published, and the leak is
  investigated first.
- C1 and C2 pass for the defaults: this is the number the benchmarks hub and the
  paper show, with the display rule from the 2026-11-23 definition.
- C2 fails for an arm: we publish the result with the miss, and say the
  trust-seed-4 figure did not hold.
- Shipping noise-025 as the default needs C1, C2, C3 and C5 for that arm.
- No arm, threshold or component changes after the first score is seen. A change
  is a dated deviation and a new label.

## Required saved records

A run is confirmatory only if all of these exist and agree:

1. `*.start.json` and `*.end.json` receipts, and `verify` exits 0.
2. `*.results.json`, `*.replicates.log`, `*.out`, `*.err`, `*.exit` (exit 0).
3. The item log (`COGNOSCENTI_ACHIRAL_ITEM_LOG`): every returned item with its
   route, score and source event ids.
4. Stream, gold, generator-seed and executable SHA-256s inside the results file,
   matching this file.
5. Missing or unmappable source count 0, and `replayMisses` 0.
6. A `SHA256SUMS` over every file above. The score tables are rebuilt from these
   files by committed code whose output hashes are pinned in a test, as
   `scripts/summarize_track_c.py` does for the Track C diagnostic. That
   script for this cohort is not written yet.

## Limits

One synthetic stream, one serving commit, retrieval only. The stream comes from
the same generator as trust-seed-4, so it tests a new draw, not a different kind
of data. It does not show how a real team's memory behaves.

## Deviations

All three entries are dated 2026-12-21, about 04:05 UTC. Replicate 1 was running
in both arms, and the summary line for replicate 0 (recall@3 and leak count) had
been read. No arm, threshold, component, build, stream or setting changes, so the
label stays.

1. **One database per arm, not per replicate.** The design says a fresh
   organization and database per replicate. Each arm has one Mongo database
   (`achiral_bench_conf_conf-defaults`, `achiral_bench_conf_conf-noise-025`)
   holding five fresh organizations, one per replicate. The organization is what
   separates replicates: each has its own vector-store tenant, and the harness
   does not start a replicate unless the server reports nothing written for that
   organization. The trust-seed-4 arms, including the order-rerun defaults behind
   the 0.934, were laid out the same way, so C4 compares like with like. The item
   log cannot show on its own that replicates did not mix, because every replicate
   replays the same event ids.
2. **The start receipts do not record this file's SHA-256.** `run_receipts.py`
   has no field for it. The registration was committed in `41dedd3` at 23:38:55
   UTC on 2026-12-20 with SHA-256
   `feb61a5482e448a7e5409f5f32b0ff71b0f0f9fcd5fedea6bfde5a6bee57bed6`. Both start
   receipts were taken at 23:47:07 UTC, and the file did not change between that
   commit and this entry.
3. **The receipts do not record the server's noise and consolidation settings.**
   They were read from each arm's database during the run instead. All five
   defaults organizations hold noise 0 and all five noise-025 organizations hold
   noise 0.25, with consolidation off and `rerank` in all ten. They will be read
   again when the arms finish.
