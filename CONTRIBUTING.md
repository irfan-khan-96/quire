# Contributing to quire

## Building and testing

```bash
cargo test
mdbook serve docs          # the book, at http://localhost:3000
python bench/bench.py      # benchmark against latexmk
```

The end-to-end tests in `tests/` skip the cases that need git, latexmk, an
engine or Biber when those tools aren't installed. In CI, `QUIRE_REQUIRE_TEX=1` and
`QUIRE_REQUIRE_TOOLS=xelatex,lualatex,biber` make those tests fail instead of
skipping.

CI (`.github/workflows/ci.yml`) runs `cargo fmt --check` and
`clippy -D warnings`, then the tests on:

- Linux with TeX Live, all three engines and Biber
- Windows with MiKTeX, all three engines and Biber
- macOS and Windows without TeX

The [arXiv corpus test](corpus/README.md) builds about 200 real papers every
night, and on pull requests that touch it.

## Releasing

1. Bump `version` in `Cargo.toml` and the `quire@vX.Y.Z` examples in
   `README.md` and `docs/src/ci.md`, and merge that through a pull request.
2. On the merged `main`, push a matching tag:
   `git tag -a v0.2.0 -m "quire v0.2.0" && git push origin v0.2.0`.

The release workflow builds Linux (x86_64 and ARM64, static musl), macOS
(Apple Silicon and Intel) and Windows binaries. It publishes them to a GitHub
Release with checksums and the install scripts, publishes the `quire-tex`
crate to crates.io, and updates the Homebrew tap and the Scoop bucket. The
book is published to GitHub Pages from `docs/` on every push to `main`.

## License

Unless you explicitly state otherwise, any contribution intentionally submitted
for inclusion in quire by you, as defined in the Apache-2.0 license, shall be
dual licensed as MIT OR Apache-2.0, without any additional terms or conditions.
