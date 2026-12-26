# Shared style files

Your lab's macros, a university thesis class or a shared `.bib` file often live
outside the paper: in a folder next to it, or in TeX's personal folder. arXiv
has neither, so papers that use them fail there.

List them in `[dependencies]`. quire finds them while you build, and
`quire pack` copies the ones the paper uses into the bundle.

```toml
[dependencies]
lab-macros = { path = "../lab-macros" }
uni-thesis = { git = "https://github.com/uni/thesis-class", tag = "v2.1" }
```

## Kinds of dependency

| Kind | Example | Where it comes from |
|---|---|---|
| Path | `{ path = "../lab-macros" }` | A local folder, relative to the project. |
| Git | `{ git = "https://…", tag = "v1.0" }` | A git repository. Use at most one of `tag`, `branch` or `rev`; with none, the default branch is used. |

Dependencies are put on TeX's search path (`TEXINPUTS`, plus
`BIBINPUTS` and `BSTINPUTS` for BibTeX and Biber), searched recursively. So
`\usepackage{lab-macros}`, `\documentclass{uni-thesis}` and
`\bibliography{shared}` find their files with no copying and no paths in your
`.tex` files.

## Adding and removing

```console
$ quire add lab-macros --path ../lab-macros
$ quire add uni-thesis --git https://github.com/uni/thesis-class --tag v2.1
$ quire remove uni-thesis
```

`quire add` keeps the comments and formatting of `quire.toml`. If the new
dependency can't be resolved (a wrong path, a tag that doesn't exist), it puts
the manifest back as it was and shows the error.

Packages of your TeX distribution, such as `siunitx`, need no entry: just use
`\usepackage{siunitx}`.

## What a dependency looks like

Any folder of `.sty`, `.cls`, `.bst` and `.bib` files. It needs no manifest: a
`quire.toml` inside a dependency isn't used. If your lab's macros need another
shared folder, list both in your paper's `quire.toml`, so the manifest shows
everything the paper needs.

## Locking and updating

The exact commit of every git dependency is written to `quire.lock`. Commit this
file, so collaborators and CI build against the same revisions.

```console
$ quire fetch                 # resolve and download; write quire.lock
$ quire update                # move every git dependency to the newest commit its tag or branch allows
$ quire update uni-thesis     # just one
```

A new upstream commit never changes your build until you run `quire update`.
See [quire.lock and the cache](reference/lockfile.md) for the details.
