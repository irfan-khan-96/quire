# Coming from Overleaf

You can keep writing in Overleaf and use quire only to check the paper for
arXiv, or work locally altogether.

## Check an Overleaf paper for arXiv

1. In Overleaf, download the project's source as a zip and unpack it.
2. In that folder, run:

   ```console
   $ quire init
   note: using existing `main.tex` as the main file
        Created document `my-paper`
   ```

3. Set the engine to match Overleaf's compiler setting (Menu → Compiler):

   ```toml
   [document]
   engine = "pdflatex"   # or "xelatex"
   ```

   arXiv doesn't offer LuaLaTeX, so a paper that uses it needs another compiler
   before you can submit it.

4. Run `quire build`. Missing packages are reported by name. Install them
   with your TeX distribution's package manager. MiKTeX can also install them
   on demand.
5. Run `quire pack`. It makes the zip for arXiv and compiles it in arXiv's TeX
   Live, which may be a different year from the one Overleaf uses (see
   [Submitting to arXiv](arxiv.md)).

Overleaf keeps everything in one flat project. That works unchanged with quire,
because paths are relative to the main file in both.

## Keep using Overleaf

`quire.toml` and `quire.lock` are plain files that Overleaf ignores, so a
project can live in both places, for example through Overleaf's git
integration. Keep `target/` out of the Overleaf project.

Overleaf can't use quire's [`[dependencies]`](dependencies.md). If the paper
needs shared style files, keep copies of them in the Overleaf project.
