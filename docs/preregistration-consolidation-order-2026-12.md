# Preregistration: consolidation rerun with the source order controlled (trust-seed-4)

Registered 2026-12-17. Frozen when committed together with the harness change
and the scoring code, before any arm launches. Each arm's start file records this
file's sha256 prefix. Later changes are dated entries under "Deviations".

## Why

In the trust-seed-4 cohort, consolidation scored lower on the registered rule and
higher on the item-level rule. Pass or fail flipped on 136 of 860 questions
across replicates, against 16 for the defaults. A summary can hold more than
three source events, and the order of its sources changed between replicates.
The logs kept only the three events that filled the slots. They did not keep the
summary's other sources, so the order cannot be averaged out afterwards.

## Questions

1. How much of consolidation's flip rate comes from source order?
2. What does the registered rule give when the order is averaged out?

## Design

- Arms: defaults, and background consolidation on. Five replicates each, top-3,
  rerank, 15 s settle, 30 min write confirmation, seed 0.
- Stream: `trust-seed-4`, SHA-256 prefix `4a41b5b0`. It is no longer fresh.
- Serving: achiral.ai `df8d940a1`, the same frozen worktree, local Docker only,
  fresh organizations and databases. Nothing runs against production.
- Harness: the commit that adds this file, built on `e72c4fb`, which contains
  `f5c6546`. It logs
  every returned item before expansion: item id, score, route, and its source
  event ids in the order the server stored them. It also expands a summary's
  sources in the order set below.
- Consolidation runs on the stream's clock, as before. The helper retries a
  failed pass or source lookup up to four and six times, a few seconds apart.
- Each arm's start file records this registration's hash.
- Preflight, 2026-12-17: a 45-question subset of `trust-seed-0`, two replicates,
  separate organizations, consolidation on, hash order. The logged items
  reproduced the run's recall in all 90 rows under the hash order, and 7 rows
  differ if the stored order is assumed, so the check can fail. A first attempt
  stopped on a vector-store timeout inside the helper, which now retries source
  lookups. Its files are kept.

## Scores

- **S1, order-averaged (primary).** Each question's expected score over random
  source orders, computed from the logged items. Each summary's order is drawn
  uniformly and independently. It is exact when the orders that can reach the
  top 3 number at most 20,000, which covers a single summary of up to 27
  sources that no other item repeats, and otherwise the mean of 2,000 seeded random orders (seed 1). The code is
  `docs/reports/mt-consolidation-order-2026-12/`. Components, replicate
  averaging and bootstrap intervals follow the earlier registration.
- **S2, fixed order (secondary).** The harness expands each summary's sources by
  ascending SHA-256 of `mt5\n` plus the event id. Every replicate and arm uses
  the same order, so order cannot cause a flip. The order has no link to time,
  name or kind of event. It is one arbitrary draw from the orders S1 averages
  over, and we report where it falls in that spread.
- **S3, item level.** As before, for comparison.
- Not used: newest-first, because the current fact is the newest event and
  Currency would rise by construction; and id order, because ids such as
  `paraphrase-010-gold` sort ahead of `paraphrase-010-same-project-1`, which
  favours Recall.
- The server's stored order is not changed. The fixed order is imposed by the
  harness. A server-side fixed order is a product change and would need a new
  serving commit.

## Hypotheses

- **R1, flips.** Under S2, consolidation's pass flips are at most 17 above the
  defaults' (2 points of 860). If more, order was not the main source.
- **R2, order effect.** Under S1, consolidation's paired Currency and Recall
  differences from the defaults each have a lower bound of at least -0.02. If so,
  the trust-seed-4 deficit was mostly an order effect. If not, it comes from how
  a summary fills three slots.
- **R3, access.** No leak, every source of every returned summary checked.
- **R4, control.** The defaults arm's MT is within 0.01 of 0.932.

## Decision rules

- Any leak blocks consolidation as a default.
- Default-on needs R3, R2 and a paired MT lower bound above 0 under S1. Anything
  less leaves it unsupported.
- The stream is used, so a pass here would still need a new stream before any
  default changes.
- If R4 fails, the rerun is not comparable and we report it as such.

## Limits

One synthetic stream, already read. One serving commit and one harness. S1 is a
Monte Carlo estimate. S2 is one order. Source order is the only thing this
changes. It does not show that consolidation helps or hurts a team's memory.

## Deviations

Dated entries only.

- 2026-12-18, before any arm finished: `order_average.py` scored a question with
  no gold event as 0.0, where the harness scores it 1.0. About 150 of the 860
  questions have no gold. A defaults check caught it: with no summaries, S1 must
  equal the hash-order score, and replicate 0 gave 0.7523 against 0.9267. Fixed
  to 1.0, with two tests; after the fix the two agree on every defaults row. Only
  the analysis code changed. The arms, the harness binary and the logs are as
  launched, so nothing needs a rerun. The sentence under Limits that S1 is a
  Monte Carlo estimate stands as written.
