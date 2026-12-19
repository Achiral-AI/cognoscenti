# arXiv submission notes: Measuring Trust in Persistent AI Memory

## Status

Not submitted. The manuscript is a draft until the dataset is deposited and its
version-specific DOI is cited in Availability and in the team-stream section.

## Metadata

- **Title:** Measuring Trust in Persistent AI Memory: Access, Currency, Recall, and Private Memory for Teams of People and Agents
- **Author:** Marvin Danig (Achiral Research)
- **Category:** cs.AI only. The account is endorsed for cs.AI; no cross-lists (the consolidation
  leakage paper went on hold with a cs.CR cross-list the account is not endorsed for).
- **License:** arXiv non-exclusive distribution license 1.0, as for JCMC and AGGR.
- **Comments:** 19 pages, 2 figures. Benchmark preprint. Code, streams and registrations: https://github.com/Achiral-AI/cognoscenti
- **Abstract (273 words, 1,765 characters):**

Persistent memory gives language models access to past interactions, but retrieval alone does not make a memory trustworthy. Korsakoff's syndrome illustrates the distinction: impaired formation of new memories can coexist with impaired source monitoring and confabulation. In shared AI memory, retrieving a record is not enough: a system must also establish where it came from, whether it is current, and whether the requester may see it.

We introduce Cognoscenti, an open benchmark for trustworthiness in shared AI memory. It scores the source events a memory returns rather than a model's answer, with no language-model judge. Memory Trustworthiness is the unweighted mean of four retrieval rates (Access, Currency, Recall, and Private Memory) and is reported only with its components, trial counts, intervals, and baselines.

In a case study of Achiral's memory API on seeded synthetic streams, two API configurations achieved Recall comparable to BM25's (0.91 against 0.89). Neither returned a private note to anyone else in 370 access trials, yet owners found their own private note in only 21 of 54 questions. On a fresh stream, a scope-filtered BM25 scored 0.06 below the API overall, lost on currency, and found owners' private notes more often. With background consolidation on, the API's score fell or rose depending on whether each source of a summary takes its own retrieval slot. On a separate, unregistered team stream, BM25 ranked a fact's original source above its restatements in 59 of 110 questions, against 45–46 for the API's two retrieval modes. Evaluations of shared memory should measure access, currency, and source attribution separately, define what counts as one retrieval, and compare against baselines that enforce the same access rules.

## Upload package

`arxiv/memory-trustworthiness-arxiv-source.tar.gz`: `paper.tex`, `paper.bbl` (precompiled
bibliography, so arXiv needs no `.bib`), and the two figure PDFs. Compiles with pdflatex from
the tarball, 19 pages, all fonts embedded. Reference PDF: `arxiv/memory-trustworthiness-reference.pdf`.
Rebuild both after the DOI is added (`latexmk -pdf paper.tex`, then repeat the package step).

The redacted team-stream evidence (December 14 API runs, December 15 baselines) is archived locally in
`evidence/track-c-2026-12-14-redacted.tar.gz`. It is separate from the arXiv
source tarball and has not been deposited. Include it with the result-file
deposit; it backs Section 7.5 and Table 6.

## Before submitting

1. Deposit both archives in `evidence/` on Zenodo as described in
   `evidence/ZENODO-DEPOSIT.md`. Add the version-specific DOI to Availability
   and cite the team-stream evidence in Section 7.5.
2. Commit the paper directory, the user-scope preregistration and its result note in
   `cognoscenti`, so the links in the paper resolve.
3. Fix `CITATION.cff`, `.zenodo.json` and `docs/implementation.md`, which still say no live run exists.
4. Check the arXiv preview: author, affiliation, both figures.
5. Wait until the consolidation leakage hold clears or is answered, so both papers aren't in moderation with open questions.
