# Memory Trustworthiness paper (draft)

One source for two deposits: the refreshed Figshare preprint (a new version of
`10.6084/m9.figshare.33288195`, replacing the August 2026 preprint that predates the
trust framing) and the arXiv submission. Not ready for either.

Build: `latexmk -pdf paper.tex` (pdflatex, as arXiv expects).

## Status

The manuscript cites the results dataset (10.5281/zenodo.25402447) and software
(10.5281/zenodo.25402277). See `ARXIV-SUBMISSION.md` for the matching abstract
and package. The web preprint and reference PDF should be byte-identical.

The [archived review copy](versions/36e1f85/README.md) preserves the 248-word
abstract and its build inputs from before the final revisions to PR 107.

## Where each number comes from

| Paper claim | Source |
|---|---|
| Score definition, pools, weights, display rule | `docs/preregistration-memory-trustworthiness-2026-11.md` |
| Seed 0 arms b2def 0.80 and b3kw 0.88; seed 0 baselines; seed 0 tokens and categories | same file, result notes; `docs/reports/memory-trustworthiness-2026-11/report.tex` |
| Seed 1 P0, P1, P2, paired differences, seed 1 baselines | `docs/preregistration-private-memory-2026-11.md` |
| Seed 2 default 0.92, flips, seed 2 baselines, deviations | `docs/preregistration-default-config-2026-11.md` |
| Scoring standard (identity, chunks, leaks) | `docs/scoring-standard.md`, `src/scoring.rs`, `src/adapter.rs` |
| Stream composition and generator | `src/generator.rs`; header of `datasets/generated/trust-seed-0/stream.jsonl` |
| Baseline definitions | `src/baselines.rs` |
| Cycles run (50.7 words) | `docs/preregistration-track-a-2026-11.md`, item 26 |
| Every MT value and interval | Rescored 2026-12-02 with `mt_score.py` from `results/track-a-2026-11/{mt,pm,default}` |
| Filtered `bm25` floor | `MT + (1 - Access) / 4`; every gold event is visible to its asker in all streams (710 per stream checked) |
| Per-member table | `mt_score_userscope.py` on `results/user-scope-2026-12/{usc-a-rerun,usc-b-rerun,baselines-full-s2}` with the seed-2 stream |
| Natural-names table | `mt_score.py` on `natural-names-baselines`, `interleave/natural-i0`, `b2/b2-r1`, `b2/b2-r025`; the unregistered pair is `ct12/` |
| Team stream section (Table 6), its sentence in the conclusion, and the team rows of Table 10 | `evidence/track-c-2026-12-14-redacted.tar.gz` preserves the API primary-pair counts, stability checks, baseline counts and per-question attribution outcomes. Generated from `results/track-c-2026-12/diagnostic-1214/` and `results/track-c-2026-12/baselines-ace8e76/` (both gitignored) with `evidence/export_dec14.py <diagnostic> <baselines> <out>`. The archive has not been deposited. |
| trust-seed-4 section (Tables 7 and 8), the Configuration limitation and the seed-4 rows of Table 10 | Registered scores: `docs/reports/mt-defaults-2026-12/analyze.py` on `results/mt-defaults-2026-12/{defaults,consolidation,noise-025,noise-080}.results.json` with the trust-seed-4 stream; output in `analysis.txt`. Baselines (incl. `bm25-scoped`): `results/mt-defaults-2026-12/baselines.results.json`. Joint intervals, workspace spread, order envelope, tie counts and the paired baseline comparison: `supplement.py`, output in `supplement.txt`. Registration `docs/preregistration-consolidation-noise-2026-12.md`; harness `f5c6546` (arms), `b5b4747` (baselines, `supplement.py`) |
| Consolidation order rerun (trust-seed-4), its provenance rows | Registration `docs/preregistration-consolidation-order-2026-12.md`, harness `0a22374`, scorer `76a1533`. Raw runs and item logs in `results/mt-consolidation-order-2026-12/` (gitignored); S1 from `docs/reports/mt-consolidation-order-2026-12/score_s1.py`, then `analyze.py`; outputs `analysis-S1.txt` and `analysis-S2.txt`. Redacted copies are in `evidence/cognoscenti-mt-results.tar.gz`. |
