# quire

[![CI](https://github.com/irfan-khan-96/quire/actions/workflows/ci.yml/badge.svg)](https://github.com/irfan-khan-96/quire/actions/workflows/ci.yml)
[![crates.io](https://img.shields.io/crates/v/quire-tex.svg)](https://crates.io/crates/quire-tex)
[![License](https://img.shields.io/badge/license-MIT%20OR%20Apache--2.0-blue.svg)](#license)

**Know that your LaTeX paper compiles on arXiv before you submit it.**

Papers that build on your computer fail on arXiv: a figure is missing from the
upload, a style file exists only on your machine, or arXiv's TeX Live is not the
version you have. quire packs exactly the files your paper uses, then compiles
that bundle on its own in the TeX Live release arXiv uses.

```console
$ cd my-paper
$ quire init
note: using existing `paper.tex` as the main file
     Created document `my-paper`
$ quire pack
   Compiling my-paper (pdflatex, profile `release`)
    Finished `release` profile in 9.17s → target/release/my-paper.pdf
   Verifying the bundle compiles with arXiv's TeX Live 2025 (texlive/texlive:TL2025-historic)
      Packed 6 files (412.0 KB) → target/arxiv/my-paper-arxiv.zip
```

Upload the zip. If something is wrong, you see the error now, not after
submitting.

## What `quire pack` does

- **Packs what TeX read, and nothing else.** Figures, `\input` files, the
  bibliography and shared style files go in. Drafts and leftovers stay out.
- **Compiles the bundle in arXiv's TeX Live** 2025 or 2023, using Docker or
  Podman. Without them, it checks with your own TeX and tells you so.
- **Follows arXiv's rules.** It catches lualatex, shell-escape, file names arXiv
  rejects and biblatex files its TeX Live can't read.
- **Removes your comments.** arXiv publishes the source, so `% reviewer 2 is
  wrong` would be public.

Every night, quire packs a set of real arXiv papers in the TeX Live 2025 image.
It currently succeeds on all 206 that plain latexmk can build there.

A passing check is strong evidence, not a guarantee:
[what it can't catch](https://irfan-khan-96.github.io/quire/arxiv.html#what-the-check-cant-catch).

## While you write

- `quire build` compiles the paper and shows each error with its file and line.
- `quire watch` rebuilds on every save. The preamble is cached, so rebuilds are
  up to 2.4× faster than latexmk.
- Style files you share between papers can come from a folder or a git
  repository, pinned to an exact commit. `quire pack` puts them in the bundle.

## Install

You need [TeX Live](https://tug.org/texlive/) or [MiKTeX](https://miktex.org/),
and [Docker](https://www.docker.com/) or [Podman](https://podman.io/) for the
check in arXiv's TeX Live.

```sh
brew install irfan-khan-96/tap/quire        # macOS and Linux
```

```powershell
scoop bucket add quire https://github.com/irfan-khan-96/scoop-bucket   # Windows
scoop install quire
```

```sh
cargo install quire-tex --locked            # from source
```

There are also [install scripts and downloads](https://irfan-khan-96.github.io/quire/installation.html).
Run `quire doctor` to check your TeX setup.

## Documentation

**[The quire book](https://irfan-khan-96.github.io/quire/)** covers everything:

- [Getting started](https://irfan-khan-96.github.io/quire/getting-started.html) and [submitting to arXiv](https://irfan-khan-96.github.io/quire/arxiv.html)
- [Shared style files](https://irfan-khan-96.github.io/quire/dependencies.html), [fast rebuilds](https://irfan-khan-96.github.io/quire/preamble-cache.html), [editors](https://irfan-khan-96.github.io/quire/editors.html) and [GitHub Actions](https://irfan-khan-96.github.io/quire/ci.html)
- Coming from [latexmk](https://irfan-khan-96.github.io/quire/migrating-latexmk.html) or [Overleaf](https://irfan-khan-96.github.io/quire/migrating-overleaf.html)

Issues and pull requests are welcome; see [CONTRIBUTING.md](CONTRIBUTING.md).

quire is independent and not affiliated with arXiv.

## License

Licensed under either of [Apache License 2.0](LICENSE-APACHE) or [MIT](LICENSE-MIT), at your option.
