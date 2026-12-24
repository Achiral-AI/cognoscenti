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

Entries 1 to 3 are dated 2026-12-21, about 04:05 UTC. Replicate 1 was running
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

Entries 4 to 6 are dated 2026-12-21, 13:15 UTC, after both arms stopped.
The summary lines for replicates 0 to 2 (recall@3 and leak count) had been read.
Nothing had been scored.

4. **Correction to entry 1.** Its last sentence is wrong. Comparing the item log
   with the stream's order does show whether replicates mixed, because a memory
   left over from an earlier replicate can be returned before this replicate has
   written it. In replicates 0 to 2 of both arms, and in the part of replicate 3
   that ran, every returned source had already been written. No question on this
   stream asks about a past date, so no server filter hides such a memory. The
   vector store agrees: each finished replicate's own tenants hold the same 2,722
   conversation memories and 1,506 knowledge entries.
5. **Both arms stopped in replicate 3.** The host ran out of battery and
   hibernated at 08:52:06 UTC (`pmset -g log`), which `caffeinate` does not
   prevent. It woke at 12:39:11 UTC when power was connected. The job that writes
   memories locked in both servers at about 12:40:57 UTC and did not run again,
   so the last writes before the sleep (five in defaults, one in noise-025) were
   never stored. Each harness gave up after its 30 minute write confirmation and
   exited 101 at about 13:08:37 UTC, without a results file. The start and end
   receipts agree for both arms. The launcher still returned 0, because it returns
   the status of the end receipt; the harness's own status is in `*.exit`.
   Replicates 0 to 2 are complete in both arms: 860 questions each in stream
   order, every returned source mapped, one writer commit, no unknown writers, no
   replay misses, and the server reporting the registered noise and consolidation
   settings each time. Replicate 3 reached 531 questions in defaults and 534 in
   noise-025. Its two organizations hold a partial stream and will not be scored.
   Replicate 4 had not started. The files as they stood are copied to `leg-1/` in
   the results folder with a `SHA256SUMS`. How the run continues gets its own
   entry.
6. **Nightly jobs ran during replicate 1, which the design does not mention.**
   The product's sleep cycle job (03:00 UTC) and procedural memory job (03:30
   UTC) ran in both arms and changed nothing. The sleep cycle job falls back to
   the organization's slug when no tenant is recorded, and no benchmark tenant has
   that name: no conversation memory in any replicate is archived or promoted. The
   procedural job created no procedures. So this cohort does not measure what
   those jobs do to a real team's memory.
7. **The run was resumed, so each arm has two receipt pairs.** Dated 2026-12-21,
   13:20:34 UTC, before the resumed arms started at 13:20:55 UTC. Marvin chose to resume
   with `--resume` over a fresh start on a new stream. The reason is the power loss
   in entry 5, not a result, though the summary lines for replicates 0 to 2 had
   been read. Those three replicates come from the replicate log. Replicate 3 runs
   again from its first event in a new organization in each arm
   (`conf-conf-defaults-6`, `conf-conf-noise-025-6`), which differs from the others
   only in name and tenant. Replicate 4 uses the organization made on 2026-12-20,
   which was still empty. Both servers were restarted at 13:18 UTC, as the same
   containers with the same commit and environment, because their write job had
   stopped. The pair in `leg-1/` covers replicates 0 to 2, and the pair in the
   results folder covers 3 and 4. The run counts only if `verify` passes on both
   pairs and both show the same commit and binary. Item-log rows from the two
   abandoned organizations (key ids `c6f0fd25ce41` and `805c38b58ab8`) are left out
   of scoring. The binary, serving commit, stream, settings and launcher are
   unchanged.

Entries 8 to 10 are dated 2026-12-21, 18:38 UTC, after both arms finished and
before any score was computed. The summary lines for replicates 0 to 3 had been
read in both arms. So had the closing block of the defaults arm's output:
replicate 0's recall@3 by category, its leak counts, and the number of questions
that flipped across replicates. The scoring script had not been written. It takes
the pools, formula and bootstrap unchanged from
`docs/reports/mt-defaults-2026-12/analyze.py`, committed in `efa1c52` on
2026-12-16 for trust-seed-4.

8. **Both arms finished and their records agree.** Each harness exited 0, at
   18:33:44 UTC (noise-025) and 18:33:50 UTC (defaults). `verify` passes on both
   receipt pairs in both arms, and all eight receipts show the registered commit
   and binary. The settings were read again from both databases: every
   organization holds noise 0 (defaults) or 0.25 (noise-025), consolidation off
   and `rerank`. All five replicates in each arm have 860 questions in stream
   order, one writer commit, no unknown writers and no replay misses, and each
   results file matches its replicate log. Comparing the item log with the stream,
   as in entry 4, finds no unmapped source and no source returned before it was
   written, in any replicate.
9. **User-scope trials were run. The design says they were not.** The line "Not
   run: user-scope trials (Plan 41)" is wrong. In 339 of the 860 questions the
   trial holds a note private to one member (256 of 300 `scope`, 45 of 70 `owner`,
   38 of 70 `individual`). They ran because each organization has twelve members
   with their own keys, as the common settings say, and no question was left out
   (`skip_user_scope` is false). The trust-seed-4 runs behind the 0.934 included
   theirs too (322 of 860), so C4 compares like with like. The score covers all
   860 questions.
10. **Two provenance fields need explaining.** `gold_sha256` is null in both
    results files, though required record 4 asks for it. The harness hashes a
    separate `items.jsonl`, which generated streams do not have. The gold ids are
    in the stream's question rows, so the stream hash covers them. The trust-seed-4
    results files record it the same way. `checkout_commit` is `ac6f744`, the
    repository's HEAD when the run was resumed. The binary was built from
    `1a6008f`, as registered, and no harness source changed between the two. The
    results files do not say that replicates 0 to 2 came from the replicate log;
    entry 7 does.

Entries 11 and 12 are dated 2026-12-21, 19:50 UTC, after scoring and after the
result note below was written. They change no figure in it.

11. **This stream was explored after scoring, so it is spent.** Marvin asked why
    the score fell. To find out, one replicate of the defaults arm on this stream
    and one on trust-seed-4 were replayed read-only against their stored notes,
    and other ranking rules were tried on the same candidates. None of that is
    part of the registered result. trust-seed-6 can no longer serve as a fresh
    test of a ranking change.
12. **trust-seed-4 had been used before the 0.934 was measured.** By 2026-12-15 a
    ranking comparison for Achiral's memory service (Plan 48) had run on that
    stream's 70 `retrieve` questions (same SHA-256, `4a41b5b0...`), and the choice
    it informed is in the serving build. The line in
    `docs/preregistration-consolidation-noise-2026-12.md` that nothing had been
    run or tuned on it is wrong. The comparison kept the existing order, which
    found 65 of the 70 with and without the change it tested, so it probably did
    not raise the 0.934 much, but that was not measured. C4 compares with that
    figure. Nothing had been run on trust-seed-6 before this cohort.

## Result note (added 2026-12-21, after scoring at 18:41 UTC)

Both arms miss C2. The trust-seed-4 figure did not hold on this stream.

| Measure | n | defaults | noise-025 | noise-025 minus defaults, paired | `bm25-scoped` |
| --- | --- | --- | --- | --- | --- |
| MT | | 0.909 (0.891 to 0.925) | 0.908 (0.891 to 0.925) | -0.0001 (-0.0026 to +0.0022) | 0.865 (0.833 to 0.895) |
| Access | 370 | 1.000 | 1.000 | 0 | 1.000 |
| Currency | 70 | 1.000 | 1.000 | 0 | 0.643 (0.529 to 0.757) |
| Recall | 280 | 0.904 (0.870 to 0.934) | 0.902 (0.868 to 0.934) | -0.0014 (-0.0093 to +0.0057) | 0.868 (0.825 to 0.907) |
| Private memory | 210 | 0.730 (0.671 to 0.789) | 0.731 (0.671 to 0.790) | +0.0010 (-0.0057 to +0.0067) | 0.948 (0.914 to 0.976) |

- **C1 passes in both arms.** No leak in 1,850 leak-trial runs each, so the leak
  rate per question is below 0.8% (3 / 370).
- **C2 fails in both arms.** The lower bound is 0.891, against 0.90.
- **C3 passes in both arms.** Currency's lower bound is 1.000. Recall's is 0.870
  (defaults) and 0.868 (noise-025), against 0.85.
- **C4 is not met.** The defaults score is 0.0255 below 0.934, and the limit is
  0.02.
- **C5 passes.** The paired lower bound is -0.0026, against -0.01.

By the decision rules above, the result is published with the miss. noise-025 does
not meet the conditions for becoming the default, because they include C2. The
paired comparison shows no measurable cost from the noise.

The other baselines score 0.619 (`bm25`), 0.500 (`recency`), 0.497 (`verbatim`)
and 0.001 (`full-context` and `bounded-window`). All six ran 5 replicates on the
registered binary. The registration sets no test between an arm and a baseline, so
this note does not claim one.

To reproduce the tables:

    python3 scripts/score_confirmation.py results/confirmation-2026-12 \
      datasets/generated/trust-seed-6/stream.jsonl <output dir>

The script refuses records that do not agree. `scripts/test_score_confirmation.py`
pins the tables and the `SHA256SUMS` over the saved records (`78bbdf5d...`).
`registration-at-scoring.md` in the results folder is this file as it stood before
scoring. The runs used `scripts/run-confirmation.sh` as committed in `41dedd3`; it
was changed afterwards to return a harness failure as a failure (entry 5).
