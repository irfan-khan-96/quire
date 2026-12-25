# Editors

quire is a command-line tool, so any editor that can run a command can use it.
Each recipe below makes the editor run `quire build` and jump to the file and
line of each error.

What every recipe relies on:

- **`quire build` works from any folder in the project.** It looks for
  `quire.toml` in the current folder and its parents, so the editor can run it
  from the file's own folder.
- **Errors come one per line, as `error: <file>:<line>: <message>`, with the
  absolute file path.** Other output lines don't have that shape, so a pattern
  that matches it picks out exactly the errors:

  ```text
  error: /home/me/paper/src/ch/one.tex:1: Undefined control sequence.
    l.1 Text \secton
                    {x}
  note: full log: target/dev/paper.log
  error: could not compile `paper`
  ```

- **The output goes to `target/<profile>/`, named after the document**, so
  `name = "paper"` gives `target/dev/paper.pdf`, `paper.log` and
  `paper.synctex.gz`.

> **Tip:** Editors that open the PDF or read the log themselves look for
> them under the main file's name, e.g. `main.pdf` for `main.tex`. For those,
> name the document after its main file (`name = "main"` for
> `main = "src/main.tex"`), or rename the main file after the document.

For tools that want more structure than the text output, there are
[JSON messages](reference/json.md).

## VS Code

### With a build task

`.vscode/tasks.json`:

```json
{
  "version": "2.0.0",
  "tasks": [
    {
      "label": "quire build",
      "type": "shell",
      "command": "quire build",
      "group": { "kind": "build", "isDefault": true },
      "problemMatcher": {
        "owner": "quire",
        "fileLocation": "absolute",
        "pattern": {
          "regexp": "^error: (.*):(\\d+): (.*)$",
          "file": 1,
          "line": 2,
          "message": 3
        }
      }
    }
  ]
}
```

**Terminal → Run Build Task** (Ctrl+Shift+B) builds and lists the errors in
the Problems panel.

### With LaTeX Workshop

If you use the [LaTeX Workshop](https://marketplace.visualstudio.com/items?itemName=James-Yu.latex-workshop)
extension, make quire its build recipe in `.vscode/settings.json`:

```json
{
  "latex-workshop.latex.tools": [
    { "name": "quire", "command": "quire", "args": ["build"] }
  ],
  "latex-workshop.latex.recipes": [
    { "name": "quire", "tools": ["quire"] }
  ],
  "latex-workshop.latex.outDir": "%WORKSPACE_FOLDER%/target/dev"
}
```

LaTeX Workshop then builds with quire on save, and it shows the PDF and the
errors from the log, if the names match (see the tip above).

## Vim and Neovim

In `~/.vimrc`, `init.vim` or a `ftplugin/tex.vim`:

```vim
set makeprg=quire\ build
set errorformat=error:\ %f:%l:\ %m,%-G%.%#
```

`:make` builds and fills the quickfix list. `:copen` shows it and `:cnext`
jumps to the next error. The `%-G%.%#` part leaves every other output line out
of the list.

## Emacs

In your init file:

```elisp
(with-eval-after-load 'compile
  (add-to-list 'compilation-error-regexp-alist-alist
               '(quire "^error: \\(.+\\):\\([0-9]+\\): " 1 2))
  (add-to-list 'compilation-error-regexp-alist 'quire))
```

Then run `M-x compile` with `quire build`. `M-g n` jumps to the next error. To
make `quire build` the default command for TeX files:

```elisp
(add-hook 'LaTeX-mode-hook (lambda () (setq-local compile-command "quire build")))
```

## Sublime Text

**Tools → Build System → New Build System…**, saved as `quire.sublime-build`:

```json
{
  "shell_cmd": "quire build",
  "working_dir": "$file_path",
  "file_regex": "^error: (.+):(\\d+): ()(.*)$",
  "selector": "text.tex.latex"
}
```

Ctrl+B (Cmd+B on macOS) builds. Click an error in the build output, or press
F4, to jump to it.

## Zed

`.zed/tasks.json` in the project:

```json
[
  {
    "label": "quire build",
    "command": "quire build",
    "cwd": "$ZED_WORKTREE_ROOT"
  }
]
```

Run it with **task: spawn**. The output opens in Zed's terminal, where
Ctrl-click (Cmd-click on macOS) on an error's `file:line` opens that line.

## Helix

Helix has no build command. Run `quire watch` in a terminal next to it, or
`:sh quire build` for a single build, which shows the errors in a popup.

## TeXstudio

1. **Options → Configure TeXstudio → Build → User Commands**: add one named
   `quire build` with the command `quire build`.
2. In the same tab, choose it as the **Default Compiler**, so F6 and F5 run it.
3. Under **PDF Viewer**, set the output folder to `target/dev`, so the viewer
   finds the PDF.

quire's output, errors included, appears in the **Messages** panel. TeXstudio's
own **Log** panel only fills in when the names match (see the tip above).

## TeXworks

**Edit → Preferences → Typesetting**, under **Processing tools**, add a tool:

- **Name:** quire
- **Program:** quire
- **Arguments:** `build`
- **View PDF after running:** off. The PDF is in `target/dev/`, which TeXworks
  doesn't look in. Open it once from there, and TeXworks reloads it after each
  build.

Pick **quire** in the toolbar's typesetting menu, then press Ctrl+T (Cmd+T on
macOS). Errors appear in the console below the editor.

## Building continuously

With any editor, `quire watch` in a terminal rebuilds whenever a file in the
project or a path dependency changes. Open the PDF in a viewer that reloads it
when it changes: SumatraPDF, Skim, Zathura, Okular and most others do.

## Forward and inverse search

The `dev` profile writes SyncTeX data next to the PDF
(`target/dev/<name>.synctex.gz`). Positions refer to your own `.tex` files,
including when the [preamble cache](preamble-cache.md) is on. To jump from a
line in the editor to the PDF (forward search), call your viewer with the PDF
in `target/dev/`:

| Viewer | Forward search |
|---|---|
| SumatraPDF (Windows) | `SumatraPDF.exe -forward-search <file.tex> <line> target/dev/paper.pdf` |
| Skim (macOS) | `/Applications/Skim.app/Contents/SharedSupport/displayline <line> target/dev/paper.pdf <file.tex>` |
| Zathura (Linux) | `zathura --synctex-forward <line>:1:<file.tex> target/dev/paper.pdf` |
| Okular (Linux) | `okular --unique "target/dev/paper.pdf#src:<line> <file.tex>"` |

Inverse search (from the PDF back to the source) is set up in the viewer, with
the command that opens your editor at a file and line. It works as with any
other LaTeX build.
