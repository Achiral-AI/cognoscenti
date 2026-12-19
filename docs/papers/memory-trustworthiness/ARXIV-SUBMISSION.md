# arXiv submission notes: Measuring Trust in Persistent AI Memory

## Status

Not submitted. The website and submission package use the same abstract.
The Availability section lists the software and dataset DOIs.

## Metadata

- **Title:** Measuring Trust in Persistent AI Memory: Access, Currency, Recall, and Private Memory for Teams of People and Agents
- **Author:** Marvin Danig (Achiral Research)
- **Category:** cs.AI only. The account is endorsed for cs.AI; no cross-lists (the consolidation
  leakage paper went on hold with a cs.CR cross-list the account is not endorsed for).
- **License:** arXiv non-exclusive distribution license 1.0, as for JCMC and AGGR.
- **Comments:** 19 pages, 2 figures. Benchmark preprint. Code, streams and registrations: https://github.com/Achiral-AI/cognoscenti
- **Abstract (219 words, 1,568 characters):**

Persistent AI memory allows people and agents to share information across interactions. Evaluating such systems requires distinguishing whether a memory retrieves relevant information, respects access boundaries, recognizes updated facts, and preserves an owner's access to private records.

We introduce Cognoscenti, an open benchmark that evaluates these properties directly from retrieved source events, without a language-model judge. Its four components, Access, Currency, Recall, and Private Memory, distinguish failures that aggregate retrieval accuracy can conceal.

In a case study of Achiral's memory API, no unauthorized event was returned across 370 distinct access questions. Yet a lexical baseline enforcing identical access rules retrieved owners' private notes more consistently. The API retrieved the current fact on all 70 update questions, compared with 66% for the baseline.

Background consolidation exposed a further problem in measurement. In the first registered experiment, consolidation reduced the benchmark score by 0.042 when each source event occupied a retrieval slot and increased it by 0.025 when each summary occupied one slot. The reversal persisted after controlling for source order.

The study evaluates one commercial system on synthetic streams developed by the same organization. Its findings do not establish generality across systems or real team histories.

Evaluations of shared AI memory must distinguish access from recall and define the unit of retrieval before comparing systems that consolidate records into summaries.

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
