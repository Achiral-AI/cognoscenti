# Website preprint at 36e1f85

This snapshot reproduces the 248-word abstract and 19-page PDF in [achiral.content PR 107](https://github.com/Achiral-AI/achiral.content/pull/107) at commit `36e1f8533c5755c35f9d948cd01a34bd716296f9`. The PDF matches the committed website file byte for byte. At that point, the manuscript in cognoscenti still contained the earlier 273-word abstract.

This review copy predates the explicit implication added during review. The 219-word version appeared in [PR 107](https://github.com/Achiral-AI/achiral.content/pull/107), followed by the 240-word revision in [PR 110](https://github.com/Achiral-AI/achiral.content/pull/110). For the current source, see the [main manuscript](../../paper.tex).

## Rebuild in a temporary directory

Run from this directory with pdfLaTeX and Poppler installed.

```sh
shasum -a 256 -c SHA256SUMS
build=$(mktemp -d)
tar -xzf source.tar.gz -C "$build"
(
  cd "$build" || exit 1
  for pass in 1 2 3; do
    pdflatex -interaction=nonstopmode -halt-on-error paper.tex || exit 1
  done
)
pdftotext paper.pdf "$build/reference.txt"
pdftotext "$build/paper.pdf" "$build/rebuilt.txt"
cmp "$build/reference.txt" "$build/rebuilt.txt"
```

The archive contains paper.tex, the precompiled bibliography, and both figures. The adjacent refs.bib is a copy of the repository bibliography for editing. Build timestamps can change the PDF checksum. The text of all 19 pages matched on a clean rebuild.
