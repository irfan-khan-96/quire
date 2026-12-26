# Getting started

## With a paper you already have

Run `quire init` in the paper's folder:

```console
$ cd my-paper
$ quire init
note: using existing `paper.tex` as the main file
     Created document `my-paper`
```

This adds a `quire.toml` and leaves your files as they are. Then build the
paper, and pack it for arXiv:

```console
$ quire build
   Compiling my-paper (pdflatex, profile `dev`)
     Caching preamble of `my-paper`
    Finished `dev` profile in 5.11s → target/dev/my-paper.pdf
$ quire pack
   Compiling my-paper (pdflatex, profile `release`)
    Finished `release` profile in 9.17s → target/release/my-paper.pdf
   Verifying the bundle compiles with arXiv's TeX Live 2025 (texlive/texlive:TL2025-historic)
      Packed 6 files (412.0 KB) → target/arxiv/my-paper-arxiv.zip
```

`target/arxiv/my-paper-arxiv.zip` is what you upload. If `pack` reports a
problem, [When the check fails](arxiv.md#when-the-check-fails) says what to do.

### How `init` finds the main file

It looks for a complete document, a `.tex` file with `\documentclass` and
`\begin{document}`, in the folder and in `src/`. When there are several:

1. It uses the file that arXiv's `00README.json` names, if there is one.
2. Otherwise it skips standalone figures and files the others `\input`, and
   prefers names like `main.tex`, `paper.tex` or `ms.tex`, then the largest file.

It lists the other candidates. If it guessed wrong, change `main` in
`quire.toml`.

It also picks the engine: xelatex for documents that load `fontspec`,
`unicode-math` or `polyglossia`, lualatex for `luacode`, and pdflatex otherwise.
Pass `--engine` to choose yourself. arXiv doesn't offer lualatex, so `quire pack`
refuses it.

## With a new paper

```console
$ quire new paper
     Created document `paper` in `paper`
```

This creates the folder below and runs `git init` in it:

```text
paper/
├── .gitignore        # ignores target/
├── quire.toml
└── src/
    └── paper.tex
```

Choose a starting point with `--template article` (the default), `report` or
`beamer`, and an engine with `--engine pdflatex|xelatex|lualatex`.

## While you write

| Command | |
|---|---|
| `quire build` | Compile once. Add `--open` to open the PDF. |
| `quire watch` | Rebuild whenever a file changes (Ctrl-C to stop). |
| `quire build --profile draft` | Use another [profile](profiles.md). |
| `quire clean` | Delete `target/`. |

You can run them from any folder inside the project. The PDF is in
`target/dev/`, and your [editor](editors.md) can run the build for you.

When TeX reports an error, quire shows its file, line and source instead of the
whole log:

```console
$ quire build
   Compiling paper (pdflatex, profile `dev`)
error: /home/me/paper/src/paper.tex:12: Undefined control sequence.
  l.12 \secton
              {Results}
note: full log: target/dev/paper.log
error: could not compile `paper`
```

Add `-v` to see latexmk's complete output.

## quire.toml

```toml
[document]
name = "paper"           # output is target/<profile>/paper.pdf
main = "src/paper.tex"
engine = "pdflatex"

[dependencies]           # style files shared between papers

[profile.draft]
class-options = ["draft"]
```

See [Shared style files](dependencies.md) for `[dependencies]` and the
[reference](reference/manifest.md) for every key.

## Building someone else's project

Building a document runs code from the project, as building with latexmk
does. The project can contain a `latexmkrc`, which is Perl that latexmk
runs. It can also set `latexmk-args` or `pretex` in `quire.toml`, and
`shell-escape = true` lets TeX run any program. Build a project you didn't
write only if you trust it, or build it in a container or a virtual machine.
