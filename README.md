# quire

[![CI](https://github.com/irfan-khan-96/quire/actions/workflows/ci.yml/badge.svg)](https://github.com/irfan-khan-96/quire/actions/workflows/ci.yml)
[![crates.io](https://img.shields.io/crates/v/quire-tex.svg)](https://crates.io/crates/quire-tex)
[![License](https://img.shields.io/badge/license-MIT%20OR%20Apache--2.0-blue.svg)](#license)

**A Cargo-like build tool and package manager for LaTeX.**

One manifest, one lockfile and one command for the whole workflow: dependencies,
builds, fast rebuilds and arXiv submissions.

```console
$ quire new thesis
     Created document `thesis` in `thesis`
$ cd thesis
$ quire add lab-macros --git https://github.com/mylab/lab-macros --tag v1.2
$ quire build
   Compiling thesis (pdflatex, profile `dev`)
    Finished `dev` profile in 2.31s → target/dev/thesis.pdf
```

📖 **[Read the quire book](https://irfan-khan-96.github.io/quire/)** for the guide and full reference.

## Features

- **Dependencies:** use local folders and git repositories of `.sty`/`.cls` files, with exact revisions locked in `quire.lock`.
- **Fast rebuilds:** the compiled preamble is cached, which makes rebuilds after an edit up to 2.4× faster than latexmk.
- **arXiv in one command:** `quire pack` builds a zip of exactly the files TeX read and checks it compiles in arXiv's own TeX Live (with Docker or Podman). In arXiv's TeX Live 2025, it works on all 206 real arXiv papers in the test corpus that latexmk can build.
- **Profiles:** draft, print and release builds from the same sources.
- **Readable errors:** each TeX error comes with its file, line and source line, or as JSON for editors and CI.
- **Works with your TeX:** quire runs on top of TeX Live or MiKTeX, on Linux, macOS and Windows.

## Install

You need [TeX Live](https://tug.org/texlive/) or [MiKTeX](https://miktex.org/) installed.

```sh
brew install irfan-khan-96/tap/quire        # macOS and Linux
scoop bucket add quire https://github.com/irfan-khan-96/scoop-bucket
scoop install quire                         # Windows
cargo install quire-tex --locked            # from source
```

Or use the install script:

```sh
curl -fsSL https://github.com/irfan-khan-96/quire/releases/latest/download/install.sh | sh    # macOS and Linux
```

```powershell
irm https://github.com/irfan-khan-96/quire/releases/latest/download/install.ps1 | iex         # Windows
```

Then run `quire doctor` to check your setup.

## Quick start

```sh
quire new paper        # a new project (or `quire init` in an existing one)
quire build            # → target/dev/paper.pdf
quire watch            # rebuild on every save
quire pack             # → target/arxiv/paper-arxiv.zip
```

A project is described by `quire.toml`:

```toml
[document]
name = "paper"
engine = "pdflatex"            # or xelatex, lualatex

[dependencies]
lab-macros = { git = "https://github.com/mylab/lab-macros", tag = "v1.2" }
my-styles  = { path = "../my-styles" }

[profile.draft]
class-options = ["draft"]      # quire build --profile draft
```

## Commands

| Command | |
|---|---|
| `new`, `init` | Create a project, or adopt an existing document |
| `build`, `watch` | Compile once, or on every change |
| `pack` | Bundle the sources for arXiv |
| `add`, `remove` | Edit dependencies |
| `fetch`, `update` | Download dependencies, or move them to newer commits |
| `clean`, `doctor` | Remove build output, or check your setup |

## In GitHub Actions

```yaml
- uses: actions/checkout@v4
- uses: irfan-khan-96/quire@v0.1.6   # installs TeX and quire, builds, uploads the PDF
```

## Learn more

- [Getting started](https://irfan-khan-96.github.io/quire/getting-started.html)
- [Dependencies](https://irfan-khan-96.github.io/quire/dependencies.html) and [profiles](https://irfan-khan-96.github.io/quire/profiles.html)
- [Fast rebuilds](https://irfan-khan-96.github.io/quire/preamble-cache.html), with benchmarks
- [Submitting to arXiv](https://irfan-khan-96.github.io/quire/arxiv.html)
- [Coming from latexmk](https://irfan-khan-96.github.io/quire/migrating-latexmk.html) or [Overleaf](https://irfan-khan-96.github.io/quire/migrating-overleaf.html)
- [`quire.toml` reference](https://irfan-khan-96.github.io/quire/reference/manifest.html) and [roadmap](https://irfan-khan-96.github.io/quire/roadmap.html)

## Contributing

Issues and pull requests are welcome. See [CONTRIBUTING.md](CONTRIBUTING.md) for building, testing and releasing.

## License

Licensed under either of [Apache License 2.0](LICENSE-APACHE) or [MIT](LICENSE-MIT), at your option.
