# Roadmap

quire builds documents, manages path and git dependencies, and packs for
arXiv today. Packages from the TeX distribution still come from whatever TeX
Live or MiKTeX is installed. The next phases make those reproducible too.

- **TeX Live packages.** Read `texlive.tlpdb`, find the packages a document
  uses by recording the files a build opens (`-recorder`) and mapping them to
  TeX Live packages, then lock each one to a TeX Live year, revision and
  checksum.
- **A per-project TeX tree.** A shared, checksum-verified cache that builds
  each project's TeX tree from a frozen TeX Live archive, so `texlive = "2025"`
  in `quire.toml` is enforced.
- **More submission targets.** Check bundles against arXiv's exact TeX Live
  version, and add journal targets (`--target ieee|acm|springer`) that check
  fonts are embedded, there are no Type 3 fonts, and the PDF is PDF/A.
- **Beyond.** Pin the engine and fonts, `quire publish` to CTAN, and
  third-party `quire-<cmd>` subcommands.
