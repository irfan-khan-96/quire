# Submitting to arXiv

```console
$ quire pack
   Compiling paper (pdflatex, profile `release`)
    Finished `release` profile in 9.17s → target/release/paper.pdf
   Verifying the bundle compiles with arXiv's TeX Live 2025 (texlive/texlive:TL2025-historic)
      Packed 6 files (0.9 KB) → target/arxiv/paper-arxiv.zip
```

Upload `target/arxiv/paper-arxiv.zip` to arXiv. The same folder holds the
unpacked bundle, `target/arxiv/paper/`, if you want to look inside first.

## What goes in

quire builds the document, then takes exactly the files TeX read, from TeX's
own record of the build:

- **Your files** keep their paths relative to the main file (or to `root`, if
  set).
- **Files from path and git dependencies** are copied to the top of the bundle,
  because arXiv can't fetch them. Their comments are kept, since they often hold
  license text.
- **Files from the TeX distribution** are left out, because arXiv has its own.
  Any other file the build read is an error, because arXiv won't have it. That
  covers an absolute `\input`, or a file somewhere else on your disk.
- **The bibliography** goes in as `<main>.bbl`, already processed. arXiv uses a
  `.bbl` it finds as it is, so a biblatex `.bbl` must be in the format arXiv's
  TeX Live reads: format 3.3 for TeX Live 2025, 3.2 for 2023. quire refuses to
  pack one in another format.
- **`00README.json`** names the main file, the engine and the TeX Live year,
  so arXiv compiles the bundle the way quire checked it.

The main file is changed in two ways:

- It starts with `\pdfoutput=1`, for pdflatex, which arXiv recommends.
- The profile's settings are written at the top, so `class-options` and
  `pretex` still apply.

**Comments are removed** the way arXiv's own cleaner does it:

- `% note` becomes `%`, which keeps the line-break behaviour.
- Lines that are only a comment, and `comment` environments, are dropped.
- `\verb`, `\url`, `\href` and verbatim environments are left alone.

## Checks

Before writing the zip, quire:

- refuses lualatex, which arXiv doesn't offer (it offers pdflatex, xelatex and
  latex)
- refuses profiles with `shell-escape`, which arXiv doesn't allow
- refuses a biblatex `.bbl` in a format arXiv's TeX Live can't read
- rejects file names arXiv won't accept (only letters, digits and `_ + - . , = /`)
- warns if the bundle is over arXiv's usual 50 MB limit
- **compiles the bundle on its own**, in a scratch folder with no dependencies
  and no personal TeX folder, using the shipped `.bbl` as arXiv does.

## Checking against arXiv's TeX Live

Your TeX may be newer or older than arXiv's, so a bundle that compiles on your
computer can still fail on arXiv. When Docker or Podman is installed and
running, `quire pack` compiles the bundle inside the official TeX Live image
for the year arXiv will use, `texlive/texlive:TL2025-historic` by default,
with no network access. The first run downloads the image, about 2.5 GB.

| `--verify` | Compiles the bundle |
|---|---|
| `auto` (default) | in arXiv's TeX Live if Docker or Podman is running, otherwise with your TeX |
| `arxiv` | in arXiv's TeX Live, and fails if there is no Docker or Podman |
| `local` | with your TeX |
| `none` | not at all (same as `--no-verify`) |

arXiv offers TeX Live 2025, its default, and 2023. Choose one with `texlive`
in `[target.arxiv]`. quire checks against that year and writes it into
`00README.json`.

The images hold each year's final TeX Live, while arXiv froze its tree partway
through the year (2025-08-03 for TeX Live 2025). Packages updated in between
can differ, so a passing check is strong evidence, not a guarantee.

The zip has sorted entries and fixed timestamps, so the same sources always
produce the same bytes.

## Settings

```toml
[target.arxiv]
profile = "release"       # default
flatten = true            # inline \input/\include into the main file (default: false)
strip-comments = true     # default
include = ["src/data"]    # extra files the build record doesn't show, e.g. data read by a package
texlive = 2025            # arXiv's TeX Live year to target: 2025 (default) or 2023
```

`strip-comments` removes `%` comments the way arXiv's own cleaner does. It
leaves `%` alone in `\verb`, `\lstinline`, `\mintinline`, `\url` and `\href`,
in verbatim-like environments (`verbatim`, `Verbatim`, `lstlisting`,
`minted`, `filecontents`, ...), and in listing environments the document
defines itself with `\lstnewenvironment`, `\DefineVerbatimEnvironment`,
`\newminted` or `\newtcblisting`. If your document takes code verbatim some
other way, set `strip-comments = false`.

`include` paths are relative to the project root and must be inside the folder
TeX runs in (the main file's folder, or `root` in `[document]`), because arXiv
resolves paths from the top of the bundle.

That folder becomes the top of the bundle. When `root` puts the main file in a
subfolder of it, the bundle keeps that layout, and `00README.json` names the
main file as the top-level file, so arXiv compiles it from the top folder just
as quire did. See [`root`](reference/manifest.md#document).
