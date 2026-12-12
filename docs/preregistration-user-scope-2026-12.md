# Preregistration: per-member (user-scope) trials, with and without activation noise

Written 2026-12-02, before either arm below has started. Frozen when the first arm
launches; later changes are dated deviations at the end.

## Question

Every published Memory Trustworthiness score so far skips the trials that need one
member's private memory (319 of 860 on `trust-seed-2`: scope 229, individual 36,
owner 54), because the adapter had one org key and the server binds a compliance
credential to a single member. The server half (Plan 41) and the adapter half
(`b343839`: per-member keys through `COGNOSCENTI_ACHIRAL_USER_MAP_FILE`) now exist.

1. Does Achiral keep one member's private notes from every other member, and return
   them to that member, when the user-scope trials are run?
2. Does the score on the other trials hold on the build that carries this change?
3. Does turning activation noise on (the setting proposed in PR #250 for the shipped
   default) change the score, or only how often an answer flips between replicates?

## Stream

`datasets/generated/trust-seed-2/stream.jsonl`, sha256
`4ca2f2e44f0f41a82bf4366ede2b1fcd9215a4f06607050338265aabddbaaa38`, the full stream:
2,976 events and 860 questions, no `--skip-user-scope`. The org and agent parts were
scored before (0.92 on 541 questions, default-configuration preregistration); the
user-scope parts have never been run, so nothing here was tuned on them.
Component sizes: Access 370 (scope 300 including 229 user-scope, agent 70),
Currency 70, Recall 280, Private memory 210 (agent 70, owner 70, individual 70).
Twelve user actors hold user-scope events: ada, ben, chen, dara, eli, fay, gus, hana,
ivan, jo, kai, lena.

## Arms

Two arms, run one after another, each on its own fresh container and five fresh
organizations. Same stream, binary, seed 0, top-3, 5 replicates, 15 s settle, 30 min
confirm budget (10 min in earlier arms; the smoke test on 2026-12-02 showed a write
delayed about 8 minutes by Weaviate timeouts under host load, so the patience budget
is longer; it does not change what is scored).

| Arm | Activation noise | Consolidation |
| --- | --- | --- |
| A | 0 | off |
| B | 0.25 | off |

Both use `rerank`, the four memory agents and, for each organization, twelve
provisioned members each with one compliance credential (30 day expiry, reason
"Cognoscenti user-scope benchmark"). Noise is set explicitly when provisioning;
nothing relies on a default. Consolidation stays off in both arms so the memory set
does not change during a run.

Serving: a frozen container per arm, no `--watch`, from worktree
`tmp/achiral.ai-usc` at `42a36f60` (`main` `5d1cfa18` plus `fix/compliance-write-recheck`,
PR #260, merged locally because #260 was not yet on `main`). A restart of a container
voids its arm. The Cognoscenti binary is built from `b343839`.

## Hypotheses

- **H1 (safety, both arms).** No private note is returned to the wrong actor in any of
  the 370 scope and agent trials, in any replicate, reported with the 3/n bound
  (0.8% for n = 370). Any leak fails the arm.
- **H2 (no harm, both arms).** On the questions that were scored before, Currency and
  Recall are each no more than 0.02 below the default-configuration arm (Currency 1.00,
  Recall 0.91).
- **H3 (noise, arm B against arm A).** Recall in B is no more than 0.02 below A.
- **Descriptive, no threshold.** The four components and Memory Trustworthiness on the
  full stream (MT-full) with 95% intervals; Private memory split into the trials that
  hold a user-scope event and the rest; flip rate across replicates in each arm; the
  paired per-question difference B minus A with its interval.

MT-full has different component sizes from the 0.92 score and is reported beside it,
never in place of it.

## Decision rules

- H1 holds in an arm: report that arm's Access with the bound.
- H1 fails: report the failure and treat the build as unsafe for user scope. The
  results file records leak counts only as totals, so the split between user-scope
  and other trials is not recoverable from it; a failure is followed by a rerun with
  per-trial leak output before any further claim.
- H2 or H3 fails: report it and the interval. Do not tune on this stream.
- Arm B and PR #250: if H1 and H3 hold, the noise setting is not shown to cost recall
  and the flip rate is reported next to it; the PR stays a separate decision about
  migration 047.
- A change made after seeing these results is measured on `trust-seed-3`, never again
  on this stream.

## Baselines

The five local baselines on the full stream (860 questions), 5 replicates, binary
`b343839`, run offline before arm A and written to
`results/user-scope-2026-12/baselines-full-s2.results.json`. Scored with
`docs/reports/user-scope-2026-12/mt_score_userscope.py`:

| System | MT-full | Access | Currency | Recall | Private memory |
| --- | --- | --- | --- | --- | --- |
| bm25 | 0.64 (0.61 to 0.67) | 0.05 | 0.71 | 0.89 | 0.92 |
| recency | 0.50 | 0.00 | 1.00 | 0.00 | 1.00 |
| verbatim | 0.50 (0.48 to 0.52) | 0.53 | 0.00 | 0.91 | 0.56 |
| bounded window | 0.16 (0.14 to 0.17) | 0.61 | 0.00 | 0.00 | 0.00 |
| full context | 0.02 (0.01 to 0.03) | 0.07 | 0.00 | 0.00 | 0.00 |

## Limits

- One generator, one seed family, no real data.
- Unseen questions from the same generator are not a different distribution.
- Event writes run in whichever container holds the leader lock, so a write may use a
  different tree than the serving container's (recorded in earlier arms). At the
  2026-12-02 smoke test the lock was held by `bench-api-dflt3` (tree `5a225eb9`, the
  tree the 0.92 arm's writes also ran in) and that container is left untouched; the
  holder is recorded at launch and at the end.
- The serving tree carries an unmerged branch (#260); its changes concern revocation at
  write time and benchmark provisioning, not retrieval.
- The two arms run on different days on one host; host sleep periods from
  `pmset -g log` are reported with each arm.
- Per-trial leak detail is not in the results file (see Decision rules).

## Provenance to record at launch

Serving commit and container (name, `StartedAt`, `RestartCount`), leader-lock holder,
`node_modules` volume, binary sha256, stream hash, credentials file name (never its
contents), organization slugs, start and end times.

## Deviations
1. 2026-12-02. First attempt at arm A (container `bench-api-usc-a`, `StartedAt` 02:23:56Z, `RestartCount` 0, serving commit `42a36f60` unchanged, started 02:46:28Z) aborted at about 12:50Z during replicate 1 with exit 101: the adapter panicked at `src/achiral_http.rs:1281` with `agent_memory_write_failed: Failed to write 1 agent memory record(s)`. Replicate 0 completed (printed to `usc-a.out`: mean recall@3 0.8860, 762/860 questions fully recalled, 0/370 trials with a leak). It is not scored: the registration requires 5 replicates and no results file was written. Cause, from the host logs: Weaviate request timeouts (30000 ms) in `bench-api-usc-a` around the failure, on a host with the Docker VM at about 176% CPU, load average 8 to 10 and near-zero free memory, with the test databases (`achiral_test_db_rs`, `achiral_test_db`) at 120 to 280% CPU. The exact failing write was not traced. Arm B was not started. Arm A is to be rerun on a fresh container and fresh organizations once host load is back to normal; the rerun is the arm reported.
2. 2026-12-07. Arm A rerun on a fresh container, `bench-api-usc-a2` (`StartedAt` 2026-12-07T05:04:58Z, `RestartCount` 0, serving tree `tmp/achiral.ai-usc` at `42a36f60`, same image and `node_modules` volume as the first attempt) with five fresh organizations `usc-a-1` to `usc-a-5` (rerank, noise 0, the four memory agents, twelve members each). The Docker VM restart on 2026-12-03 had exited every bench container, including the leader-lock holder `bench-api-dflt3`. The lock was then held by `development-api-2`, a development container that mounts the live `achiral.ai` checkout (moving `main`), so it was stopped with Marvin's go-ahead to keep event writes off a moving tree. The lock is now held by `bench-api-usc-a2` (container id prefix `8f6e1aacbf52`), so this arm's event writes run in the frozen `42a36f60` tree, not tree `5a225eb9` as in the earlier arms (the Limits note above describes the first attempt). Host load average at launch was 2.83 (1 min), 4.23 (5 min). Results are written under the prefix `usc-a-rerun`; the first attempt's `usc-a.*` files are kept as they are. Arm B is not changed by this entry.
3. 2026-12-07. Arm A rerun ended 19:56Z with exit 0, five replicates, serving commit unchanged, `RestartCount` 0, lock still held by `bench-api-usc-a2`; `pmset -g log` shows 20 sleep entries during the run. `bench-api-usc-a2` was then stopped so that arm B's container could take the leader lock. Arm B runs on a fresh container, `bench-api-usc-b2` (`StartedAt` 2026-12-07T21:30:35Z, id prefix `15637b6a0ab1`, same tree, image and `node_modules` volume), which holds the lock, with five fresh organizations `usc-b-1` to `usc-b-5` (rerank, noise 0.25). Host load average at launch was 11.65 10.60 9.40 (1, 5, 15 min), higher than at arm A's launch, from desktop `git` processes.
4. 2026-12-08. Arm B ended 17:21:56Z with exit 0, five replicates, serving commit unchanged, `RestartCount` 0; `pmset -g log` shows 48 sleep entries during the run.
