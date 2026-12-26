# Submitting to arXiv

```console
$ quire pack
   Compiling paper (pdflatex, profile `release`)
    Finished `release` profile in 9.17s → target/release/paper.pdf
   Verifying the bundle compiles with arXiv's TeX Live 2025 (texlive/texlive:TL2025-historic)
      Packed 6 files (412.0 KB) → target/arxiv/paper-arxiv.zip
```

1. Run `quire pack`.
2. Upload `target/arxiv/paper-arxiv.zip` to arXiv.
3. Read the PDF arXiv produces before you confirm the submission. quire checks
   that the paper compiles, not that it looks right.

The unpacked bundle is in `target/arxiv/paper/`, if you want to look inside
first.

## The check

quire copies the bundle to an empty folder and compiles it there, with no access
to the rest of your project, your shared style files or your personal TeX
folder. A file that didn't make it into the bundle is an error now, not on
arXiv.

When Docker or Podman is running, it does this inside the official TeX Live
image for the year arXiv will use, with no network access. The first run
downloads the image, about 2.5 GB. Without Docker or Podman it uses your own
TeX and says so. That still finds most missing files, but not differences
between your TeX and arXiv's. MiKTeX also still sees style files you added to
it yourself.

| `--verify` | Compiles the bundle |
|---|---|
| `auto` (default) | in arXiv's TeX Live if Docker or Podman is running, otherwise with your TeX |
| `arxiv` | in arXiv's TeX Live, and fails if there is no Docker or Podman |
| `local` | with your TeX |
| `none` | not at all (same as `--no-verify`) |

arXiv offers TeX Live 2025, its default, and 2023. Choose one with
[`texlive`](#settings). quire checks against that year and writes it into the
bundle's `00README.json`, which tells arXiv which one to use.

quire also refuses to pack a paper that:

- uses lualatex, which arXiv doesn't offer (it offers pdflatex, xelatex and
  latex)
- needs `shell-escape`, which arXiv doesn't allow
- has a biblatex `.bbl` in a format arXiv's TeX Live can't read
- has file names arXiv won't accept (only letters, digits and `_ + - . , = /`)
- reads files from outside the project, its dependencies and the TeX
  distribution

It warns when the bundle is over 50 MB.

### What the check can't catch

- **Package updates within the year.** The image holds the final state of TeX
  Live 2025, while arXiv froze its copy on 2025-08-03. A package that changed in
  between can behave differently there.
- **arXiv's own processing.** quire runs latexmk. arXiv runs its own system,
  which can add checks of its own.
- **How the PDF looks.** A paper can compile and still have a figure in the wrong
  place.

If arXiv rejects a bundle that passed, please
[open an issue](https://github.com/irfan-khan-96/quire/issues). That is a bug in
quire.

## When the check fails

| Message | What to do |
|---|---|
| ``File `lab.sty' not found`` | The file is only on your computer. Put its folder in [`[dependencies]`](dependencies.md), or copy the file next to the paper. |
| A figure or data file isn't found | TeX's record of the build doesn't show it. Add it to [`include`](#settings). |
| An error inside a package, only in arXiv's TeX Live | The package is a different version there. Try the other year with `texlive`, or avoid the newer feature. |
| `the bibliography is in biblatex .bbl format …` | Your biblatex doesn't match the year. Set `texlive` to the year it matches, or build with that year's TeX Live. |
| `arXiv does not compile with lualatex` | Change `engine` to `pdflatex` or `xelatex`. |
| `enables shell-escape` | For `minted`, use its `frozencache` option and ship the cache with `include`. |

The full log of a failed check is in `target/arxiv/verify/`.

## What goes in the bundle

quire builds the paper, then takes exactly the files TeX read, from TeX's own
record of the build:

- **Your files** keep their paths, relative to the main file's folder (or to
  `root`, if you set it).
- **Shared style files** from `[dependencies]` are copied to the top of the
  bundle, because arXiv can't fetch them.
- **The bibliography** goes in as `<main>.bbl`, already processed. arXiv uses it
  as it is.
- **`00README.json`** names the main file, the engine and the TeX Live year.
- **Files from your TeX distribution** stay out, because arXiv has its own.

The main file gets two additions at the top: `\pdfoutput=1` for pdflatex, and
the [profile](profiles.md)'s settings.

The same sources always produce the same zip, byte for byte.

### Comments

arXiv publishes your source, so quire removes comments from your `.tex` files:

- `% note` becomes `%`, which keeps the line-break behaviour.
- Lines that are only a comment, and `comment` environments, are dropped.

It leaves `%` alone where it isn't a comment: in `\verb`, `\lstinline`,
`\mintinline`, `\url` and `\href`, in verbatim-like environments (`verbatim`,
`Verbatim`, `lstlisting`, `minted`, `filecontents`, ...), and in listing
environments you define with `\lstnewenvironment`, `\DefineVerbatimEnvironment`,
`\newminted` or `\newtcblisting`. If your paper takes code verbatim some other
way, set `strip-comments = false`.

Comments in shared style files are kept, since they often hold license text.

## Settings

All optional, in `quire.toml`:

```toml
[target.arxiv]
texlive = 2025            # arXiv's TeX Live year: 2025 (default) or 2023
include = ["src/data"]    # extra files, e.g. data that a package reads
strip-comments = true     # default
flatten = false           # default; true puts \input and \include files into the main file
profile = "release"       # default
```

`include` paths are relative to the project folder. They must be inside the
folder TeX runs in, because that folder becomes the top of the bundle.

That is the main file's folder, unless you set
[`root`](reference/manifest.md#document). With `root`, a main file in a
subfolder stays there, and arXiv compiles it from the top folder just as quire
did.
