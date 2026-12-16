# Track C: December 14, 2026 diagnostic (redacted evidence)

This local archive supports the exploratory Team Memory paragraph in the
preprint. It is not a Memory Trustworthiness run: the diagnostic used 500
synthetic development questions without human review and a top-five cutoff.
The five local baselines were rerun on December 15 with the same harness
executable and stream; their counts match the December 13 baseline run. Each mode ran on five fresh
organizations with the same set of questions; index 0 is the primary pair,
and indices 1--4 are stability checks, not additional independent questions.

- `replicates.csv`: metrics for ten runs. The primary pair completes 8/90
  versus 25/90 decision histories and ranks the original before all returned
  copies in 46/110 versus 45/110 attribution trials (rerank, then AGGR).
- `pairs.csv`: paired differences and discordant counts. Record means rerank;
  replay means AGGR. Recall and edge gains are proportions, not percentages.
- `question-pairs.csv`: synthetic question IDs, scenario labels, outcome
  flags, and counts for each pair. Use `*_full` for lineage completion and
  `*_hit` for attribution. A lineage edge counts when both endpoints appear.
- `baselines.csv`: counts for `bm25`, `verbatim`, `recency`, `full-context`
  and `bounded-window` (one deterministic run each). `bm25` ranks the original
  first in 59/110 attribution trials and leaks on 128/500 questions.
- `baseline-attribution.csv`: per-question attribution outcome for each
  baseline. Joined to `question-pairs.csv` index 0, `bm25` alone succeeds on
  25 questions against rerank's 12, and on 26 against AGGR's 12.
- `provenance.json`: executable, stream, gold and code fingerprints, shared
  by both API modes and the baseline rerun, rank
  cutoff, seeds, replicate count and fixed settings.
- `SHA256SUMS`: run `shasum -a 256 -c SHA256SUMS` after extraction.

The paired audit passed. The launcher for AGGR replicate 4 failed a source
checkout check after saving its results and before writing its end receipt.
A separate verification found no serving container or worker restart, the
same ingestion version on all 15,800 candidates, and agreement between the
result audits and finished logs. The run is retained for diagnosis only.
The departure control simulated a departure; it did not test actual revocation.

The export includes only allowlisted numeric fields, synthetic question IDs,
scenario labels, and provenance fingerprints. It excludes raw result JSON,
question and event text, retrieved identifiers, request and response payloads,
actor and workspace identifiers, credentials, local paths, and infrastructure
logs. This is sufficient to check the reported counts, not to replay the run.
