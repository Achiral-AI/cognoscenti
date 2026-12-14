# Auditing a replay

Run `cognoscenti build-info` to inspect the embedded build commit, SHA-256
of the executable and the current checkout without starting a replay.
A packaged build may lack Git metadata. Freeze the executable and keep the
stream and adjacent `items.jsonl` with their checksums. The generator seed
comes from the stream header. The run seed controls bootstrapping. The
configuration digest covers replay settings and an allowlist of non-secret
switches. Credentials, member maps and endpoint addresses stay out of it.

## Evaluation deployment

Use an isolated evaluation deployment. Supply the full revision of each
process through `INFERENCE_EVAL_BUILD_SHA`, including the scheduler that
actually writes memory. Check the API and writer revisions independently.
Keep consolidation off for a fixed-store comparison. Each replicate needs
a fresh organization and a distinct key. The Achiral scoring path checks
`GET /v1/memory/write-usage` before ingest and after retrieval. It refuses
existing events, candidates or ledger calls at the start, unknown or mixed
writer builds, missing settings, failed collection searches and replay misses.
Use a fresh tenant for synchronous agent memory too. The event ledger covers
the asynchronous writer and cannot certify independently stored agent data.

For a paired comparison, use `INGESTION_LLM_MODE=record` in one arm and
`replay` in the other, on both the API and workers. Keep one recording
available across the isolated tenants. With completed files run
`cognoscenti compare-audits record.json replay.json`. The command reads
local results only. It checks cohort, executable, control settings, API and
writer identity, matching candidate evidence, call counts and zero replay
misses. The digest uses writer-acknowledged text, event identity, candidate
type, collection and private/shared partition. It cannot prove identical
vector indexes or owner mappings. Keep an independent provisioning record.
This comparison applies to the event-backed arms. Use the primary metrics
and stopping rules frozen for the track.

## Freezing team review

Export a fresh review sheet with the team tooling. It includes the asker,
all candidates (including the private leaver note), author, timestamp,
channel, scope and directed edges. Keep synthetic private fixtures within
the review group. Complete every decision before importing a frozen set.
The importer checks the original context, item membership, authorized
gold, edge endpoints and hard negatives. Drop and replace items requiring a
different graph. Partial exports can be saved for further review. A partial
summary blocks scoring. Keep the stream, gold, summary and checksum file
together. Scoring verifies the approved questions, answers and checksums.
An imported stream retains a review header, so losing the summary or
gold file stops scoring. A generated set without a review summary
remains exploratory.

## Reading the evidence

- Each system retains every replicate. The headline rows use replicate zero.
  Matching uses the question ID and replicate index. Binary comparisons use
  exact McNemar on replicate zero. Subsequent rows report stability only.
  The paired lineage interval resamples decision-level edge fractions.
- Each question retains ranked stream IDs, scores, gold and competing ranks
  (one-based, null for missing), edge endpoints and authorization decisions.
  A missing source ID or an unknown event invalidates the access verdict.
  The error preserves the known forbidden count. Check the failed log entry
  before replacing an interrupted tenant. A valid empty response is distinct
  from an invalid response. Transport failures can leave only a start record.
- Resume requires the same executable, gold, stream and configuration.
  Complete rows are validated and reused. Replace the tenant for any started,
  unfinished replicate. Use `rebuild-results` for older pass-only logs.
  Those logs cannot reconstruct rank, partial recall or writer identity.
- For a private miss, match SHA-256 of the JSON-encoded synthetic event ID
  against `usage.evaluation.writtenEvents`. Check `visible_gold`, then
  `eligible_gold`, then the returned ranks. The visible pool has already
  passed authorization. Absence there cannot distinguish a visibility issue
  from a search miss. Never relax access checks to improve recall.
- `returned_bytes` and `returned_cl100k` cover returned evidence.
  `injected_bytes` and `injected_cl100k` include the query. Fields are
  tokenized separately with cl100k_base. Check `source_text_fallbacks`
  before comparing costs. These are retrieval inputs. No reader prompt,
  framing overhead or inference bill is measured. Legacy word counts remain
  available. Use the write ledger for ingestion and report estimated calls.
- `latency_us` includes all retrieval routes and retries. The replicate
  reports nearest-rank p50 and p95, serial concurrency and available graph
  counters. `settle_us` measures waiting before the query.
  `confirmed_after_us` measures elapsed time from request start until the
  batch is confirmed written, an upper bound affected by polling and other
  events. A successful write alone does not guarantee retrieval.

## December owner investigation

Offline review matched the saved stream hash
`4ca2f2e44f0f41a82bf4366ede2b1fcd9215a4f06607050338265aabddbaaa38`
and ordered question IDs in both 860-question result files to ten finished
pass vectors. The member asking each of the 54 owner questions matched the
private event owner. The same 21 passed and the same 33 missed at both zero
and 0.25 noise in every repetition. The 16 agent-owner items passed.
The 33 member misses included 14 of 24 Docs items, 10 of 15 email items and
9 of 15 Slack items. Both arms recorded 33 or 35 words including the query
for 32 of those misses. One miss had 43. These are old word-count estimates.

The missing `owner-NNN-q` numbers were
`000 002 003 009 010 011 014 015 017 018 019 024 025 027 028 032 033 034
037 039 049 050 054 055 056 058 059 061 065 066 067 068 069`.
The saved rows have no ranked IDs or stage trace. They do not establish a
leak, missing write, incorrect member mapping or ranking cause. They give
no evidence that switching noise alone restores these notes.
