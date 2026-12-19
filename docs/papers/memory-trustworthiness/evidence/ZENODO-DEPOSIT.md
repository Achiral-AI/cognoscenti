# Zenodo dataset deposit

Status: published 2026-12-18 as https://doi.org/10.5281/zenodo.25402447 (Dataset), with both archives below.

**Title:** Cognoscenti Benchmark for Memory Trustworthiness: Results and Redacted Team-Stream Evidence

**Creator:** Marvin Danig (Achiral Research), ORCID 0009-0001-4191-3805.

**Description:** Results and scoring scripts for the preprint *Measuring Trust
in Persistent AI Memory: Access, Currency, Recall, and Private Memory for Teams
of People and Agents*. The December 7–8, 2026 full-stream case study evaluated
Achiral's memory API and local baselines on 860 seeded synthetic questions.
Both API arms scored 0.90 on Memory Trustworthiness; no private note went to anyone
else in 370 access trials, while owners retrieved their own note on 21 of 54 owner
questions. The December 14 team-stream export is a separate exploratory diagnostic,
not another Memory Trustworthiness run; it includes the December 15 rerun of
the local baselines on the same stream and harness build. A third, registered set of runs on a new stream (December 16–17) tested background consolidation and non-deterministic retrieval; no arm returned a private note to anyone else. A registered rerun on the same stream (December 17–18) averaged out the order of each summary's sources; consolidation still scored below the defaults, and no arm returned a private note to anyone else. No other vendor products were evaluated. Each archive includes SHA256SUMS; `shasum -a 256 -c SHA256SUMS` verifies every file. Identifiers and internal settings are redacted; no score depends on them.

**Related software:** https://doi.org/10.5281/zenodo.25402277

**Code and streams:** https://github.com/Achiral-AI/cognoscenti

The dataset and redacted evidence use CC BY 4.0. Cognoscenti and the included
scoring scripts remain under Apache-2.0; see the included software license
and notice.

Deposit both `cognoscenti-mt-results.tar.gz` and
`track-c-2026-12-14-redacted.tar.gz` as files in the same record.
After publication, cite the version-specific dataset DOI in Availability
and in the team-stream section (7.5), then rebuild the arXiv source
and PDF.
