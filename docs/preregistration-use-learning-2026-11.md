# Pre-registration: the use-learning stream

Status: written 2026-11-21, before the generator exists and before any run on this stream.
Plan 40 Stage 5 item 1. The stream is specified in `use-learning-stream.md`. Anything changed
after the first report-seed run is recorded below as a dated deviation, not edited in place.

## Goal

Real numbers that show where the existing ACT-R memory earns its place, or that it does not.
Both results are published as measured.

## Arms

Every arm replays the same stream on fresh orgs (`rerank` mode, noise 0, a new org per replicate),
5 replicates, `--top-k 3`, 2 s blind settle, `--skip-user-scope` not needed (org scope only).

| Arm | System | Setting | Explicit use feedback |
|---|---|---|---|
| `off` | `achiral` | `x-achiral-retrieval-params` `{"activationWeightScale":0}` | `COGNOSCENTI_ACHIRAL_USE_FEEDBACK=1` |
| `shipped` | `achiral` | no header (shipped activation) | `COGNOSCENTI_ACHIRAL_USE_FEEDBACK=1` |
| `shipped-nofb` | `achiral` | no header | none (feedback-off control; the variable unset) |
| `b2` | `achiral` | `{"activationRangeWeight":1.0}` | `COGNOSCENTI_ACHIRAL_USE_FEEDBACK=1` |
| `bm25` | `bm25` | the local baseline | n/a |
| `usecount` | `usecount` | `bm25`'s top 20, then among those within 10% of the top bm25 score, the one used more often first | n/a |

`off` still records reinforcement but the activation term has no effect on ranking, so it is the
same store and clock with ACT-R switched out of the ranking. `shipped-nofb` isolates what explicit
feedback adds: `recall` itself still reinforces what it returns in `rerank`, so it is "no explicit
reinforce call", not "no reinforcement" (stated beside the arm in the report). `b2` needs an
achiral.ai build with `activationRangeWeight` (`feat/benchmarks` at `e9a6eb65` or later); the
adapter's echo check stops the run if the server did not use the setting. The single value 1.0 is
registered here; no other value is run on the report seed. `usecount` is a new local baseline
with no free parameter except the registered 10% window and the registered top 20.

## Seeds

- Generator seed for the tuning stream: 17. Used only to check the stream is valid (lint) and
  that the baselines behave sanely. No arm result on seed 17 may lead to a change of the design.
- Generator seed for the report stream: 4242. First generated after the generator is committed
  and frozen. Different from the tuning seed.
- Bootstrap and report seed: 0, as in the live runs (`stats.rs`).

If the generator is changed after the first run on seed 4242, the change is a registered
deviation and the report-seed runs are redone in full.

## Not tuned toward a win

Sizes, kinds, counts, the Zipf exponent, the wording count, the bins, the arms and the values
above are fixed by this document and `use-learning-stream.md`. Nothing is adjusted after seeing
any arm's result. A run is not repeated because its result was unwelcome.

## Metrics

Per question: recall@3 (binary here, one gold fact per question) and top-1 hit, tokens injected.
Each reported with n and a 95% percentile bootstrap interval over questions (`stats.rs`),
per arm, by kind, by use bin, and for original against reworded wording. A bin under 10
questions is "n too small". Flip rate across the 5 replicates with its interval. Leaks are not
measured here (no private scope in this stream).

Paired comparison. For two arms, the same question in the same replicate order is a pair. The
reported difference is the mean per-question recall difference with a bootstrap 95% interval; the
paired test is the exact McNemar test (`mcnemar_exact`) on replicate-0 outcomes (replicates 1 to
4 are reported as a check, not pooled into one test).

## The decision rule (written before any run)

Primary comparison, the only one that can support a claim of improvement: `pop` questions in the
highest use bin with n of at least 30, `shipped` against `off`. If that bin has fewer than 30
questions the primary comparison is not run and the result is reported as underpowered.

"Recall improves with use" is claimed for an arm only if the curves cross, meaning all of:

1. in the first-ask bin (use 0) the arm's recall minus `off`'s has a 95% interval that is not
   entirely above zero (so any gain is not just a different starting point);
2. in the highest use bin the arm's recall minus `off`'s is above zero with its 95% interval above
   zero and a paired exact test p below 0.05;
3. the arm's own recall in the highest bin is above its own recall in the first-ask bin, with
   non-overlapping intervals.

Otherwise no claim of improvement with use is made, and the result is published as measured,
with the curves.

The same test applies to `b2` against `off`, and separately to `shipped` and `b2` against
`usecount`. There is one primary test; the others are secondary and are reported with their
intervals, not as claims.

Harms are reported with equal weight. On `rare` (C behind a popular D) and `change` (the current
fact against the used old one), any arm whose recall minus `off`'s has a 95% interval entirely
below zero is reported as a loss from use, whatever `pop` shows. A statement that ACT-R "earns
its place" needs the `pop` gain and no such loss; with a `pop` gain and a loss the result is
stated as both. A `pop` gain only against `usecount` in the end is "no better than counting",
and is stated so.

No claim is made about ACT-R memory in general, only about this stream, org scope, and these
arms. `shipped-nofb` against `shipped` is reported as the effect of explicit feedback on top of
the automatic reinforcement of `recall`.

## Deviations

- 2026-11-21, before any run on this stream: the explicit-feedback switch is the environment
  variable `COGNOSCENTI_ACHIRAL_USE_FEEDBACK=1`, not a `--feedback gold` flag. The behaviour is
  as registered: after each question the retrieved gold memories are reinforced; nothing else.
  The arms table above is reworded to match.
- 2026-11-21, before any report-seed run and any Achiral arm run: the primary metric is top-1,
  not recall@3. Every arm runs with `--top-k 1`, so "recall" in the metrics and the decision rule
  above means recall@1 (one gold fact per question, so it is the top-1 hit). Reason: on the
  tuning stream (seed 17) the local bm25 baseline scored recall@3 of 1.0 in every category,
  because a topic has only two near-twin notes and the top 3 always holds both; recall@3 cannot
  show a gain or a loss there. This was found from a baseline's behaviour on seed 17, not from
  an Achiral arm, and no arm result chose the new metric. The generator, seeds, arms, bins and
  the decision rule itself are unchanged. The `--top-k 3` in the arms paragraph is superseded by
  this entry. Seed 17 top-1 for the two local baselines, seen before this entry: bm25 pop 0.817,
  change 0.500; usecount pop 1.000, change 0.500.
- 2026-11-26, before the first report-seed arm: the report stream was generated once from the
  committed generator (binary built from commit `f926f1e`, generator unchanged since the
  2026-11-21 entries): `--generate-use-learning ... --seed 4242`, lint clean, 585 questions,
  sha256 `81fd8328b841266d4b9acefeb7119feec454c286dd0b0dc8dd91a87d75b1e7ab`. Arms run one after
  another against one frozen container (`bench-api-ta`, achiral.ai `c81b4881`, started
  2026-11-25T20:34Z with `HEADLESS_AGENT_ALLOW_ORG_WIDE_TOKENS=true`, which these arms do not use).
  Stated limit: the explicit reinforce route does not increment `qualifiedUses` or
  `qualifiedTrials`. This does not affect any registered arm, because `utilityWeight` defaults to 0
  (`services/memory/RetrievalParams.js`) and no arm sets it, so U_i never enters ranking.

## Results: report seed 4242, run 2026-11-26

Stream sha256 `81fd8328…e7ab`, 585 questions (pop 300, rare-d 150, rare-c 30, change 90, tail 15), top-k 1,
5 replicates, seed 0, 2 s settle, 10 min confirm budget, fresh orgs per arm (`rerank`, noise 0, no agents),
Cognoscenti binary `f926f1e`, achiral.ai `c81b4881` in container `bench-api-ta` (started 2026-11-25T20:34:22Z),
serving commit unchanged after each run. Arms ran one after another: `off` 08:18-10:12Z, `shipped`
10:12-12:05Z, `shipped-nofb` 12:05-13:59Z, `b2` (rerun) ending 18:49Z; the local `bm25` and `usecount` ran at
08:18Z. Recall is recall@1. Intervals are 95% bootstrap intervals over the 585 questions; paired
comparisons use replicate 0. Flip rate 0/585 in every arm (95% upper bound 0.5% by 3/n); no leak in any
trial (no private scope in this stream).

| Arm | Overall | pop (n=300) | change (90) | rare-d (150) | rare-c (30) | tail (15) |
|---|---|---|---|---|---|---|
| `off` | 0.930 (0.908-0.950) | 0.953 | 0.844 | 0.973 | 0.767 | 0.867 |
| `shipped` | 0.920 (0.896-0.940) | 0.957 | 0.833 | 0.980 | 0.533 | 0.867 |
| `shipped-nofb` | 0.915 (0.891-0.937) | 0.953 | 0.833 | 0.967 | 0.533 | 0.867 |
| `b2` (range 1.0) | 0.921 (0.899-0.944) | 0.987 | 0.833 | 0.980 | 0.267 | 0.867 |
| `bm25` | 0.812 (0.779-0.844) | 0.783 | 0.500 | 1.000 | 1.000 | 1.000 |
| `usecount` | 0.923 (0.901-0.944) | 1.000 | 0.500 | 1.000 | 1.000 | 1.000 |

By use bin on `pop` (use 0 / 1-2 / 3-6 / 7+; n 30 / 59 / 61 / 150): `off` 1.000 / 0.864 / 0.918 / 0.993;
`shipped` 1.000 / 0.881 / 0.918 / 0.993; `b2` 1.000 / 0.949 / 0.984 / 1.000; `usecount` 1.000 in every bin;
`bm25` 1.000 / 0.881 / 0.754 / 0.713.

Decision rule applied as registered. The primary comparison (`pop`, highest bin, n=150 ≥ 30, `shipped`
against `off`) shows no gain (0.993 against 0.993): **no claim that recall improves with use** is made for
`shipped`, `shipped-nofb` or `b2`, against `off` or against `usecount`. Harms: `shipped`, `shipped-nofb`
and `b2` each **lose on `rare-c`** against `off` (paired 95% interval entirely below zero; 0.533, 0.533,
0.267 against 0.767, n=30) and against `usecount`. So the registered statement is: no improvement with
use, and a loss on the rare-after-popular case. `b2` is higher than `off` on `pop` overall (0.987 against
0.953) but that is not the registered primary comparison and its highest-bin difference (1.000 against
0.993) is not significant. Against `usecount` overall the Achiral arms differ by −0.009 to +0.007 with
intervals spanning zero (`off` +0.007, −0.021 to +0.034; exact McNemar p 0.71 for `off`, 0.90 for `shipped`,
0.64 for `shipped-nofb`, 1.00 for `b2`): no clear difference. Against `bm25` all four Achiral arms are ahead
(McNemar p < 0.0001). `shipped` against `shipped-nofb`, the effect of explicit feedback on top of recall's
own reinforcement, is 0.920 against 0.915 (not tested separately; the intervals overlap fully).

Limits. One stream, org scope, 5 replicates that did not differ (a deterministic run at noise 0, so the
replicates add no variance to the intervals; the intervals come from questions). `shipped-nofb` is "no
explicit reinforce call", not "no reinforcement". The explicit reinforce route does not increment
`qualifiedUses` or `qualifiedTrials`; no registered arm sets `utilityWeight` (default 0), so this did not
affect any arm. The per-arm "commit" shown in the report manifest is the Cognoscenti checkout's HEAD when
each arm started (`9d453d5` for the first four runs, `512eb7d` for `b2`, which started after the merge of
the adapter branch); every arm ran the same binary `f926f1e`. Candidate writes ran in whichever
container held the deployment's job scheduler (see below), so the write path is not guaranteed to be the
serving commit's code.

Deviations in the run. The `b2` arm was run three times. First attempt: replicates 0-2 finished, then a
MongoDB outage (about 15:50Z; slow health checks, `MongoServerSelectionError` on `db:27017`) restarted
the API worker inside `bench-api-ta` at 15:52Z (the container was not restarted), a `reinforce` call took
60 s and returned 404 after "Reinforcement lock lease lost", and the arm was voided under the
one-restart rule; the files are in `ul/b2-voided/` and are not used. Second attempt: the same outage left
no container running the `write memory candidates` job (the scheduler lock sat on another bench container,
which was then stopped), 130 events stayed unconfirmed for 10 min and the run died at once (`ul/b2-voided2/`).
Third attempt, after the lock moved to `development-api-2` (16:27Z) and the job ticked again: the
reported `b2` result, on fresh orgs `ct-ta-ul-b2g-1` to `-5`, container uptime unbroken, no worker
restart during it. No arm was repeated because of its result.
