# Introduction

quire tells you whether your LaTeX paper compiles on arXiv before you submit
it.

arXiv compiles your source itself, on its own computers. A paper that builds
for you can still fail there:

| What goes wrong | What quire does |
|---|---|
| A figure or `\input` file is missing from the upload. | Packs every file TeX read while building the paper. |
| A style file exists only on your computer. | Compiles the bundle where only its own files and TeX Live exist. |
| arXiv's TeX Live is older or newer than yours. | Compiles the bundle in the TeX Live release arXiv uses. |
| The `.bbl` came from a biblatex arXiv can't read. | Checks the file's format before packing. |
| Comments meant for your co-authors become public. | Removes them from the packed source. |

One command does all of it:

```console
$ quire pack
   Compiling paper (pdflatex, profile `release`)
    Finished `release` profile in 9.17s → target/release/paper.pdf
   Verifying the bundle compiles with arXiv's TeX Live 2025 (texlive/texlive:TL2025-historic)
      Packed 6 files (412.0 KB) → target/arxiv/paper-arxiv.zip
```

quire also builds the paper while you write it, with fast rebuilds and errors
that name the file and line. It runs on top of your TeX Live or MiKTeX; it does
not replace it.

## How well it works

Every night, quire builds and packs a fixed set of 253 arXiv papers from many
fields, inside the TeX Live 2025 image. Plain latexmk can build 206 of them
there, and quire currently packs all 206. The other 47 have no TeX source, or
don't build with plain latexmk either.

That measures quire against arXiv's TeX Live release, not against arXiv itself.
[What the check can't catch](arxiv.md#what-the-check-cant-catch) lists the
differences.

## Where to go next

- [Install quire](installation.md), then follow
  [Getting started](getting-started.md) with a paper you already have.
- [Submitting to arXiv](arxiv.md) explains the check and what to do when it
  fails.
- Coming from [latexmk](migrating-latexmk.md) or
  [Overleaf](migrating-overleaf.md)? Those pages cover what changes.

quire is an independent project, not affiliated with arXiv.
