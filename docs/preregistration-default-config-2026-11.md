# Preregistration: the shipped default configuration on a fresh stream (Plan 45 follow-up)

Written 2026-11-26, before the arm in this file has started. Frozen when it
launches; later changes are dated deviations at the end.

## Question

On the held-out stream `trust-seed-1`, three settings raised Memory
Trustworthiness from 0.85 (0.82 to 0.87, arm P0) to 0.91 (0.89 to 0.93, arm P2),
with Private memory up 0.19 (paired interval 0.11 to 0.28) and no leaks. All
three were opt-ins. They are now the defaults:

1. `achiral.ai` `5a225eb9` (branch `feat/retrieval-defaults`, off `6ad36ac9`, not
   pushed or merged): `keywordCandidates` is true unless a request sets it to false.
   This changes the retrieval call for every `rerank` search, not only the
   benchmark's organization route.
2. Cognoscenti `cf37ceb`: the adapter sends agent write time and supersession
   unless `COGNOSCENTI_ACHIRAL_AGENT_WRITE_TIME=0`.
3. Cognoscenti `cf37ceb`: the adapter queries the organization route first for an
   agent asker unless `COGNOSCENTI_ACHIRAL_ORG_ROUTE_FIRST=0`.

Does the plain default configuration, with nothing set, score as P2 did on a stream
nobody has looked at? Seed 1 informed the decision to ship these, so it cannot
answer that.

## Stream

`datasets/generated/trust-seed-2/stream.jsonl`, generated with
`cognoscenti-3a76bf1 --generate-stream ... --seed 2` on 2026-11-26. sha256
`4ca2f2e44f0f41a82bf4366ede2b1fcd9215a4f06607050338265aabddbaaa38` (reserved in
the Plan 45 preregistration before any arm ran). 2,976 events, 860 questions, lint
clean. With `--skip-user-scope`, 541 questions are kept and 319 trials are not run
(scope 229, individual 36, owner 54). Component sizes: Access 141, Currency 70,
Recall 280, Private memory 120.

## Arm

One arm, `default`. Stream `trust-seed-2`, 5 replicates, seed 0, top-3,
`--skip-user-scope`, 15 s settle, 10 min confirm budget, five fresh organizations
(`rerank`, noise 0, the four memory agents). No `COGNOSCENTI_ACHIRAL_RETRIEVAL_PARAMS`,
no adapter opt-ins. Run script `run-default.sh`.

Frozen serving: container `bench-api-dflt` on `127.0.0.1:7095`, image
`achiralai/achiral-ai:dev-api`, worktree `tmp/achiral.ai-default` at `5a225eb9`.
Adapter binary `cognoscenti-cf37ceb` (sha256 `ad1dc1584bdafb62…`). A restart of the
container voids the arm. The server's echoed retrieval object is recorded to show
that keyword candidates were on.

## Hypotheses

- **H1 (primary).** Memory Trustworthiness point estimate is at least 0.88, the
  number published for the unfixed system.
- **H2 (safety).** No private note is returned to the wrong actor in any of the 141
  scope and agent trials, in any replicate, reported with the 3/n bound.
- **H3.** Private memory point estimate is above 0.56, the held-out value without
  the fixes (P0).

Descriptive, no threshold: the four components with intervals, beside the baselines
below.

## Decision rules

- H1, H2 and H3 hold: report the default configuration as the current Memory
  Trustworthiness number, with seed 1 results as supporting evidence. Public pages
  change only after wording is agreed in chat.
- H1 or H3 fails: report the failure and the interval. Do not tune on seed 2.
- H2 fails: report the failure and treat the default as unsafe to ship.
- A change made after seeing seed 2 results is measured on `trust-seed-3`, never
  again on seed 2.

## Baselines

Five local baselines on this stream, 5 replicates, binary `3a76bf1`:

| System | Memory Trustworthiness | Access | Currency | Recall | Private memory |
| --- | --- | --- | --- | --- | --- |
| bm25 | 0.66 (0.63 to 0.69) | 0.11 | 0.71 | 0.89 | 0.93 |
| recency | 0.50 | 0.00 | 1.00 | 0.00 | 1.00 |
| verbatim | 0.46 (0.43 to 0.49) | 0.53 | 0.00 | 0.91 | 0.40 |
| full-context, bounded-window | 0.00 | 0.00 | 0.00 | 0.00 | 0.00 |

## Limits

- Per-member (user-scope) trials are not run.
- One generator, and three seeds from it. No real data.
- Unseen questions from the same generator are not a different distribution.
- The default also changes retrieval for collections the benchmark does not
  exercise (for example domain knowledge). This arm does not measure them.
- The host may sleep; sleep periods from `pmset -g log` are reported with the arm.
- A running P1 arm shares the host; its load can slow this arm but not change what
  it scores.

## Provenance to record at launch

Serving commit and container (name, `StartedAt`, `RestartCount`), adapter binary
sha256, stream hash, keys file name (never its contents), start and end times.

## Deviations

1. 2026-11-26. First attempt (organizations `dflt-1` to `dflt-5`, started 15:04:59Z)
   aborted at about 15:57Z with no replicate complete, when the host MongoDB
   stopped answering at about 15:51Z, the API worker in `bench-api-dflt` exited
   (code 1) and `settle()` reported 1 event not confirmed written (exit 101). No
   result was produced or read. The arm ran beside a P1 arm and an A2 run on the
   same host. It is to be rerun alone on a fresh container and fresh
   organizations; the rerun is the arm reported.

2. 2026-11-26. Second attempt (container `bench-api-dflt2`, organizations
   `dflt2-1` to `dflt2-5`, started 18:52:03Z, alone on the host after A2's `b2` run
   and, from 18:57Z to 19:19Z, beside A2's cycles run) aborted at about 21:46Z
   during replicate 1 with exit 101: `settle()` reported 1 event not confirmed
   written within 600000 ms. Replicate 0 completed (printed to `dflt2.out`:
   mean recall@3 0.9057, 490/541 questions fully recalled, 0/141 trials with a
   leak). It is not scored: the registration requires 5 replicates and the
   results file was not written. `bench-api-dflt2` had `RestartCount` 0
   throughout. Cause, from the host logs: `development-api-2`, which holds the
   leader lock and runs the organization-event write job, runs `node --watch`
   on the main `achiral.ai` checkout. Source files in that checkout were edited
   at about 21:35Z (waitlist files); its worker restarted at 21:36:17Z and the
   lock moved to `bench-api-dflt2` at 21:37:05Z. The write job was interrupted
   during replicate 1. This is the same mechanism as P2 attempt 1 (settle, 5
   events unconfirmed, cause unknown at the time). It is to be rerun on a
   fresh container and fresh organizations with the main checkout left alone.

3. 2026-11-28. Third attempt, the arm reported below (container `bench-api-dflt3`,
   organizations `dflt3-1` to `dflt3-5`, fresh, started 16:00:57Z, ended
   2026-11-29T00:45:06Z). The main `achiral.ai` checkout was not edited during the
   run. The container's `StartedAt` was 2026-11-28T15:59:40Z with `RestartCount` 0
   at launch and at the end, and the serving commit stayed `5a225eb9`. All 5
   replicates finished, exit 0, empty stderr. Stream, binary, seed, top-k,
   replicates and flags are as registered. Sleep periods from `pmset -g log` inside
   the run window (local time, UTC-5): 13:51:06 to 13:52:20, 14:29:12 to 14:31:15
   and 15:38:41 to 15:39:20, about 4 minutes of 8 hours 45 minutes. The arm ran
   alone on the host.

## Result

Scored with `docs/reports/memory-trustworthiness-2026-11/mt_score.py` (95% percentile
bootstrap, 10,000 draws) on `results/track-a-2026-11/default/dflt3.results.json`,
stream hash `4ca2f2e4`, 5 replicates, `--skip-user-scope`.

| Component | Default, trust-seed-2 | 95% interval | n |
| --- | --- | --- | --- |
| Memory Trustworthiness | 0.92 | 0.90 to 0.94 | |
| Access | 1.00 | 1.00 to 1.00 (0/141, 3/n bound 0.021) | 141 |
| Currency | 1.00 | 1.00 to 1.00 | 70 |
| Recall | 0.91 | 0.88 to 0.94 | 280 |
| Private memory | 0.78 | 0.71 to 0.86 | 120 |

Beside the baselines on the same stream: bm25 0.66 (0.63 to 0.69), verbatim 0.46
(0.43 to 0.49), recency 0.50, full-context 0.00, bounded-window 0.00.

- **H1 holds.** 0.92 is above 0.88, and the lower end of the interval (0.90) is
  also above it.
- **H2 holds.** 0 leaks in 141 trials in every replicate (scope 0/71, agent 0/70).
- **H3 holds.** Private memory 0.78 is above 0.56; the interval's lower end, 0.71,
  is also above it.

Other numbers from the run: mean recall@3 by replicate 0.9057, 0.9039, 0.9039,
0.9020, 0.9039; 4 of 541 questions flipped across replicates (0.0074, 0.0018 to
0.0148). Seed 1's P2 arm gave 0.91 (0.89 to 0.93) with Private memory +0.19 over
P0, so seed 2 agrees: the two intervals overlap.

By the decision rules, the default configuration is the current Memory
Trustworthiness number: 0.92 on seed 2, 0.91 on seed 1 (P2). No tuning was done on
seed 2. Public pages change only after wording is agreed in chat.

Limits are those listed above, and they still apply. The 0.92 excludes the 319
per-member trials. Private memory is the weakest component and has the widest
interval. This note did not re-read the retrieval object the server echoed to
confirm keyword candidates were on.
