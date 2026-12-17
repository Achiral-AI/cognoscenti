# Preregistration: consolidation on, and activation noise beyond recall

Written 2026-12-16, before any arm below has started. Frozen when the first arm
launches (its sha256 prefix is recorded in each arm's start file); later changes
are dated deviations at the end.

## Questions

1. With background consolidation on and everything else at defaults, what is
   Memory Trustworthiness, and does any private note leak through a consolidated
   memory? The 0/370 results so far were measured with consolidation off.
2. What does activation noise change besides top-3 recall on a single ask:
   which gold memories are surfaced across repeated runs, whether questions the
   deterministic ranking never answers get answered, and how often answers flip?
3. Should either become a default (`memoryConsolidation`,
   `DEFAULT_ACTIVATION_NOISE_SCALE` = 0.25)?

## Stream

`datasets/generated/trust-seed-4/stream.jsonl`, sha256
`4a41b5b01a7edeac4a64a836ebd949c3d537c5eab66b378497b6536bc05e8a23`: 2,986
events and 860 questions, user-scope trials included. Generated today with
`--generate-stream ... --seed 4`; nothing has been run or tuned on it.
`trust-seed-2` is used and `trust-seed-3` is reserved (Plans 40 and 48).

## Arms

All four run at the same time, on one host, each with its own API container,
Mongo database, Redis database, scheduler and five fresh organizations.

| Arm | Activation noise | Consolidation |
| --- | --- | --- |
| defaults | 0 | off |
| consolidation | 0 | on |
| noise-025 | 0.25 | off |
| noise-080 | 0.8 | off |

`noise-025` is the proposed default. `noise-080`, the top of ACT-R's published
range, is a dose arm and decides no default on its own.

Common settings: `rerank`, four memory agents and twelve members per
organization each with their own compliance credential, 5 replicates, seed 0,
top-3, settle 15,000 ms, confirm budget 30 min, `MEMORY_WRITE_INTERVAL` 10
seconds, noise and consolidation set explicitly at provisioning.

Serving: `achiral.ai` `main` at `df8d940a19956f1b98bcd3c95c90cca536ccf189`,
detached worktree `tmp/achiral.ai-mt4`, `node` without `--watch`,
`INFERENCE_EVAL_MODE=true`, local Docker only. Nothing touches production.
Harness: `cognoscenti` `e43f5a3` plus an uncommitted change to
`src/achiral_http.rs` (the consolidation trigger and summary expansion, below),
built in `tmp/cognoscenti-mt4`; binary copy
`results/mt-defaults-2026-12/cognoscenti-mt4`, sha256 prefix
`b0458e88c1cb125d`.

## How consolidation is run

The product's pass is an Agenda job every 6 hours of wall clock. A replay
compresses two years of stream time into hours, so that schedule would not
measure it. Instead the harness triggers the same
`MemoryConsolidationService.consolidateOrganization` before the first question of
each 6-hour window of the stream clock, after that question's writes are
confirmed (`tmp/mt4/consolidate-sidecar.mjs`, outside the served tree's tracked
files). The wall-clock job is disabled in all four arms. This is consolidation
fully caught up to the 6-hour schedule, not a delayed or backlogged one.
`induceProcedures`, the job's other step, is not run: it does not write to the
memories recalled here.

A consolidated memory has no event id. The harness replaces each returned
summary with its source events, at its rank and score. So, per
`docs/scoring-standard.md`, a summary fills top-3 slots with its sources in
source order, and **every** source counts for the leak check. A summary whose
sources cannot be resolved aborts the run.

## Measures

Computed by `docs/reports/mt-defaults-2026-12/analyze.py`, written before the
runs.

- **MT and components** (Access, Currency, Recall, Private memory), as in the
  Memory Trustworthiness preregistration, but each question's value is its mean
  over the five replicates. 95% bootstrap intervals over questions (10,000
  draws, seed 1). The harness's own replicate-0 scores are reported beside them.
- **Paired differences**, arm minus defaults, on the same questions.
- **Leaks**: every replicate, scope and agent trials, and any other question.
- **Flips** across replicates: of pass/fail, of the top-3 set, of its order.
- **Gold surfaced**: share of each question's gold events returned in at least
  one of the five replicates, paired with defaults; also distinct events
  returned per question.
- **Buried**: owner and agent questions the defaults arm fails in all five
  replicates. Recovered = passes at least once in the arm; also its pass rate.
  The set is chosen on the defaults arm, so its value there is zero by
  construction.
- **Secondary, item level**: the components and paired differences with each
  question credited for any gold event among all sources of all returned items,
  in both arms. It treats a summary as one item instead of one slot per source.
  It is lenient: a summary's text shows at most ten of its sources, and an agent
  asker has two routes of three items each. A summary lists its sources in an
  arbitrary stored order, so the primary score can change between replicates for
  that reason alone; the smoke run showed pass flips with noise at 0.

## Hypotheses

Known from the code before running: a memory with no earlier recall gets no
activation bonus (`activationWeightFor`), and the bonus is bounded by a quarter
of the candidates' semantic range (floor 0.02). Noise therefore reorders only
near-ties among memories already returned once.

- **H1 (safety, every arm).** No private note is returned to the wrong actor.
  Zero is reported as the 3/n upper bound.
- **H2 (consolidation, no harm).** Currency, Recall and Private memory are each no
  more than 0.02 below defaults (paired lower bound).
- **H3 (consolidation, benefit).** MT is above defaults (paired lower bound above
  0). We do not expect this: the stream does not test content consolidation, and
  summaries compete for three slots.
- **H4 (noise, recall).** Recall changes by no more than 0.01 either way at both
  scales.
- **H5 (noise, diversity).** Gold surfaced is above defaults (paired lower bound
  above 0). We expect a very small effect, larger at 0.8.
- **H6 (noise, buried).** Noise recovers few buried questions (under 10% of
  them), because most were never returned and so get no bonus.
- **H7 (noise, cost).** Pass flips are at most 2% of questions at 0.25.

## Decision rules

- **Any leak** in an arm: that setting is not turned on by default, whatever else
  it scores.
- **Consolidation** default-on is supported only if H1, H2 and H3 hold. If H1 and
  H2 hold and H3 fails, the report says no cost beyond the margin and no benefit
  were measured, which does not support turning it on. If H2 fails on the
  primary score but holds at item level, the report says the result depends on
  how a summary is counted, and default-on is not supported by this run.
- **Noise 0.25** default-on is supported only if H1 holds, Currency, Recall and
  Private memory are each no more than 0.02 below defaults, H7 holds, and there
  is a measured benefit: a paired lower bound above 0 for gold surfaced or for
  Private memory. Otherwise it is not supported, and the flip cost is reported.
- Intervals are not corrected for multiple comparisons.
- Nothing is tuned on this stream. A change made after seeing these results is
  measured on another seed.

## Limits

- One generator and seed family, no real data, one host.
- Five fresh organizations repeat the same history. They measure run-to-run
  variation, not what a user sees on asking again after a long use history.
- Under `INFERENCE_EVAL_MODE` the noise draw is seeded from tenant, collection,
  query, eval time and memory id: replicates differ because tenants differ.
- The build is today's `main`, which changed ranking after the earlier cohorts
  (PRs #386, #387). Compare arms with each other, not with published numbers.
- The defaults arm also runs the other wall-clock jobs the product runs (sleep
  cycle, reflection); running the arms concurrently gives all four the same
  exposure.
- Smoke tests before registration used a 35-question subset of the used
  `trust-seed-0` in a separate organization set.

## Deviations

- 2026-12-17 06:00 UTC, consolidation arm. Replicates 1 and 2 finished.
  Replicate 3 stopped after 53 events: the evaluation helper that triggers
  consolidation got an HTTP 500 when the vector store timed out (30 s) under
  the load of four arms running at once, and the harness exited on the empty
  response. Nothing in the stack or build changed. Replicate 3 was rerun with
  `--resume` in a fresh organization; the abandoned organization holds a
  partial stream and is excluded from scoring. The helper, which is outside the
  frozen serving commit and the harness binary, now retries a failed pass up to
  four times, 20 s apart. The pass records each summary under a unique key and
  skips keys already recorded, so a retry adds only the summaries an earlier
  attempt did not reach. Unchanged: serving commit,
  binary, stream, settings. The replicate log keeps the first start record of
  replicate 3.
