# arXiv submission notes: Measuring Trust in Persistent AI Memory

## Status

Draft 8557404. The revised abstract and source package differ from the original publication in PR 107.
The Availability section lists the software and dataset DOIs.

## Metadata

- **Title:** Measuring Trust in Persistent AI Memory: Access, Currency, Recall, and Private Memory for Teams of People and Agents
- **Author:** Marvin Danig (Achiral Research)
- **Category:** cs.AI only. The account is endorsed for cs.AI; no cross-lists (the consolidation
  leakage paper went on hold with a cs.CR cross-list the account is not endorsed for).
- **License:** arXiv non-exclusive distribution license 1.0, as for JCMC and AGGR.
- **Comments:** 19 pages, 2 figures. Benchmark preprint. Code, streams and registrations: https://github.com/Achiral-AI/cognoscenti
- **Abstract (240 words, 1,617 characters):**

A shared AI memory can protect private records from unauthorized access yet fail to retrieve them for their owners. Aggregate retrieval accuracy can conceal this distinction.

We introduce Cognoscenti, an open benchmark that evaluates shared AI memory directly from retrieved source events, without a language-model judge. Its four components measure whether the system respects access boundaries (Access), retrieves current facts (Currency), finds relevant evidence (Recall), and returns private notes to their owners (Private Memory).

We evaluated Achiral's ACT-R-inspired memory system through its public API. Across 370 distinct access questions, the system returned no unauthorized events. It retrieved the current fact among the top three source events on all 70 update questions, compared with 66% for BM25 under identical access rules. BM25 retrieved the owner's private note on all 70 owner questions. Achiral did so on 57 questions in every replicate and on 59 in at least one.

In the first registered test of background consolidation, the benchmark score fell by 0.042 when each source event occupied one retrieval slot and rose by 0.025 when each summary occupied one slot. The reversal persisted after controlling for source order.

Achiral developed the benchmark, generated the synthetic streams, and built the only memory product tested. The findings may not generalize to other architectures or real team histories.

Benchmarks for shared AI memory should measure access and recall separately and define what counts as one retrieval before comparing systems that consolidate records into summaries.

## Upload package

`arxiv/memory-trustworthiness-arxiv-source.tar.gz`: `paper.tex`, `paper.bbl` (precompiled
bibliography, so arXiv needs no `.bib`), and the two figure PDFs. Compiles with pdflatex from
the tarball, 19 pages, all fonts embedded. Reference PDF: `arxiv/memory-trustworthiness-reference.pdf`.
The archive contains the same paper.tex and paper.bbl as the manuscript directory.
The team-stream evidence is part of the dataset cited in Availability and is separate from the upload package.

## Before submitting

1. Confirm that the approved website PDF matches the reference PDF.
2. Check the arXiv preview for the author, affiliation, abstract, and both figures.
3. Check the status of the consolidation leakage paper before submitting.

## Rebuild the local package

Run from this directory after rebuilding the paper and bibliography. The two figures are tracked in the reports directory. The generated archive is local.

```sh
set -e
mkdir -p arxiv/src
cp paper.tex paper.bbl arxiv/src/
figures=../../reports/memory-trustworthiness-2026-11-28/figures
cp "$figures/fig2_components.pdf" "$figures/fig8_categories.pdf" arxiv/src/
COPYFILE_DISABLE=1 tar czf arxiv/memory-trustworthiness-arxiv-source.tar.gz \
  -C arxiv/src paper.tex paper.bbl fig2_components.pdf fig8_categories.pdf
cp paper.pdf arxiv/memory-trustworthiness-reference.pdf
```

Extract the archive into an empty directory and run pdfLaTeX three times. Compare the resulting text with the reference PDF before uploading.
