# Roadmap

quire has one job: if `quire pack` says a bundle is ready, arXiv compiles it.
What's next is whatever makes that more certain.

- **Closer to arXiv's TeX Live.** Bundles are checked in the final TeX Live
  image of each year, while arXiv froze its own copy partway through. Checking
  against that exact state would close the gap.
- **Plain `latex` (DVI).** arXiv still compiles papers this way, and quire
  can't build them yet.
- **A larger test corpus**, so that more kinds of papers are checked every
  night.

Not planned: installing TeX packages, which TeX Live and MiKTeX already do, or
publishing packages to CTAN.
