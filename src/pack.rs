//! `quire pack --target arxiv`: turn a project into a self-contained source
//! bundle that compiles on arXiv.
//!
//! The document is built first with TeX's recorder on, so the `.fls` file lists
//! every file TeX actually read. Project files keep their paths relative to the
//! folder TeX runs in (`document.root`, by default the main file's folder),
//! which becomes the top of the bundle. Files from path and git dependencies
//! are copied ("vendored") to the top of the bundle, because arXiv cannot fetch
//! them. Files from the TeX
//! distribution are left out, because arXiv has its own. The generated `.bbl`
//! goes in too, because arXiv does not run Biber.

use std::collections::{BTreeMap, BTreeSet};
use std::fs::{self, File};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::Command;

use anyhow::{Context, Result, anyhow, bail};
use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, DateTime, ZipWriter};

use crate::compile::{self, BuildRequest, comment_start};
use crate::diagnostics::{self, Reporter};
use crate::filelock;
use crate::manifest::{ARXIV_TEXLIVE, Engine};
use crate::project::{Project, normalize, tex_path};
use crate::resolve::Resolution;
use crate::shell;

/// arXiv's usual limit for a submission's source files.
const SIZE_LIMIT: u64 = 50 * 1024 * 1024;
const IMAGE_EXTENSIONS: [&str; 5] = ["pdf", "png", "jpg", "jpeg", "eps"];
/// Environments whose contents are literal, so `%` is not a comment there.
/// Environments a document defines itself (`\lstnewenvironment`, ...) are
/// found by [`custom_verbatim_envs`].
const VERBATIM_ENVS: &[&str] = &[
    "verbatim",
    "verbatim*",
    "Verbatim",
    "Verbatim*",
    "BVerbatim",
    "LVerbatim",
    "spverbatim",
    "lstlisting",
    "minted",
    "alltt",
    "tcblisting",
    "filecontents",
    "filecontents*",
];
/// Commands that take their argument verbatim, like `\verb`.
const VERBATIM_COMMANDS: &[&str] = &["verb", "Verb", "lstinline", "mintinline", "spverb"];

/// Where `quire pack` checks that the bundle compiles on its own.
#[derive(Debug, Clone, Copy, PartialEq, Eq, clap::ValueEnum)]
pub enum Verify {
    /// In arXiv's TeX Live when Docker or Podman is available, else locally.
    Auto,
    /// In a container with the TeX Live year arXiv will use.
    Arxiv,
    /// With the TeX installed on this computer.
    Local,
    /// Not at all.
    None,
}

pub struct PackRequest {
    pub target: String,
    pub profile: Option<String>,
    pub verify: Verify,
    pub verbose: bool,
    pub reporter: Reporter,
}

pub fn pack(project: &Project, resolution: &Resolution, req: &PackRequest) -> Result<PathBuf> {
    if req.target != "arxiv" {
        bail!("unknown target `{}` (supported: arxiv)", req.target);
    }
    let doc = project.manifest.document.as_ref().ok_or_else(|| {
        anyhow!("`{}` has no [document] section, so there is nothing to pack", project.manifest.name())
    })?;
    let cfg = project.manifest.target.get("arxiv").cloned().unwrap_or_default();
    let profile_name = req.profile.clone().or(cfg.profile.clone()).unwrap_or_else(|| "release".into());
    let profile = project.manifest.profile(&profile_name)?;
    if profile.shell_escape {
        bail!(
            "profile `{}` enables shell-escape, which arXiv does not allow\n\
             help: for minted, use its `frozencache` option and ship the cache with `include` in [target.arxiv]",
            profile.name
        );
    }
    if doc.engine == Engine::Lualatex {
        bail!(
            "arXiv does not compile with lualatex (it offers pdflatex, xelatex and latex)\n\
             help: switch `engine` in [document] to pdflatex or xelatex"
        );
    }
    let texlive = cfg.texlive.unwrap_or(ARXIV_TEXLIVE[0]);

    // 1. Build, so the recorder knows every file TeX read.
    let built = compile::build(
        project,
        resolution,
        &BuildRequest { profile: profile.name.clone(), verbose: req.verbose, reporter: req.reporter },
    )?;

    let layout = compile::layout(project, doc)?;
    let main = normalize(&layout.main)?;
    let tex_dir = normalize(&layout.tex_dir)?;
    // The main file's path in the bundle, e.g. `paper.tex` or `sub/paper.tex`.
    let main_name = layout.main_rel;
    let main_stem = main.file_stem().unwrap().to_string_lossy().to_string();
    let out_dir = project.target_dir().join(&profile.name);
    let mut recorded = Vec::new();
    for fls_path in &built.recorder_files {
        let fls = fs::read_to_string(fls_path)
            .with_context(|| format!("failed to read the recorder file `{}`", project.display(fls_path)))?;
        recorded.extend(parse_fls(&fls));
    }

    // 2. Decide which recorded files go into the bundle.
    let root = normalize(&project.root)?;
    let target_dir = root.join("target");
    let vendor_dirs = resolution.search_dirs();
    let personal = personal_tex_tree();
    let mut files: BTreeMap<String, PathBuf> = BTreeMap::new();
    // Recorded files outside the project and its dependencies; checked below.
    let mut elsewhere = Vec::new();
    for input in recorded {
        let Ok(path) = normalize(&input) else { continue };
        if path == main || path.starts_with(&target_dir) || path.is_dir() {
            continue;
        }
        if let Ok(relative) = path.strip_prefix(&tex_dir) {
            add_file(&mut files, tex_path(relative), path.clone())?;
        } else if vendor_dirs.iter().any(|d| path.starts_with(d)) {
            // Found through the search path, so TeX finds it by name at the top of the bundle.
            let name = path.file_name().unwrap().to_string_lossy().to_string();
            add_file(&mut files, name, path.clone())?;
        } else if path.starts_with(&root) {
            bail!(
                "`{}` is outside the folder TeX runs in (`{}`)\n\
                 help: arXiv resolves paths from the top of the bundle; move the file under that folder, \
                 or set `root` in [document] to a folder that contains it",
                project.display(&path),
                project.display(&tex_dir)
            );
        } else if personal.as_ref().is_some_and(|p| path.starts_with(p)) {
            shell::warn(format!(
                "`{}` comes from your personal TeX tree, which arXiv does not have; \
                 make it a path dependency or add it to `include`",
                tex_path(&path)
            ));
        } else if has_source_extension(&path) {
            elsewhere.push(path);
        }
        // Fonts, maps and formats belong to the TeX distribution, which arXiv provides.
    }
    let missing = not_in_distribution(&elsewhere);
    if !missing.is_empty() {
        let list: Vec<String> = missing.iter().map(|p| format!("  {}", tex_path(p))).collect();
        bail!(
            "these files were read from outside the project, its dependencies and the TeX distribution, \
             so arXiv won't have them:\n{}\n\
             help: move them into the project, or make their folder a path dependency",
            list.join("\n")
        );
    }

    let main_source = fs::read_to_string(&main).with_context(|| format!("failed to read `{}`", main.display()))?;

    // Graphics the recorder may miss (xelatex and lualatex do not always record them).
    let mut tex_sources = vec![main_source.clone()];
    for (dest, src) in &files {
        if dest.ends_with(".tex") && src.starts_with(&tex_dir) {
            tex_sources.push(fs::read_to_string(src).unwrap_or_default());
        }
    }
    for source in &tex_sources {
        for graphic in included_graphics(source) {
            if let Some(path) = find_graphic(&tex_dir, &graphic) {
                let dest = tex_path(path.strip_prefix(&tex_dir).unwrap());
                files.entry(dest).or_insert(path);
            }
        }
    }

    for extra in &cfg.include {
        let path = normalize(&project.root.join(extra)).with_context(|| format!("`include` entry `{extra}`"))?;
        let Ok(relative) = path.strip_prefix(&tex_dir) else {
            bail!("`include` entry `{extra}` must be inside the folder TeX runs in (`document.root`)");
        };
        if path.is_dir() {
            for file in walk(&path)? {
                add_file(&mut files, tex_path(file.strip_prefix(&tex_dir).unwrap()), file.clone())?;
            }
        } else {
            add_file(&mut files, tex_path(relative), path.clone())?;
        }
    }

    // 3. The main file: \pdfoutput first (arXiv looks at the first lines), then the
    //    profile's settings, then the document, optionally with \input files inlined.
    let mut body = main_source.clone();
    if cfg.flatten {
        let mut inlined = BTreeSet::new();
        body = flatten(&tex_dir, &body, &mut inlined, 0)?;
        files.retain(|dest, _| !inlined.contains(dest));
    }
    let mut main_text = String::new();
    if doc.engine == Engine::Pdflatex {
        main_text.push_str("\\pdfoutput=1\n");
    }
    main_text.push_str(&compile::profile_prelude(&profile, &main_name, &main_source));
    main_text.push_str(&body);

    let strip = cfg.strip_comments.unwrap_or(true);
    // Listing environments the document defines itself keep their `%` too.
    let mut own_sources = vec![main_source.clone()];
    for (dest, src) in &files {
        if src.starts_with(&tex_dir) && [".tex", ".sty", ".cls"].iter().any(|e| dest.ends_with(e)) {
            own_sources.push(String::from_utf8_lossy(&fs::read(src).unwrap_or_default()).into_owned());
        }
    }
    let verbatim_envs = custom_verbatim_envs(&own_sources);
    let maybe_strip =
        |text: &str, strip: bool| if strip { strip_comments_keeping(text, &verbatim_envs) } else { text.to_string() };
    let mut entries: BTreeMap<String, Vec<u8>> = BTreeMap::new();
    entries.insert(main_name.clone(), maybe_strip(&main_text, strip).into_bytes());
    for (dest, src) in &files {
        let bytes = fs::read(src).with_context(|| format!("failed to read `{}`", src.display()))?;
        // Only the project's own .tex files are rewritten; vendored packages keep
        // their comments (often license text).
        let bytes = if strip && dest.ends_with(".tex") && src.starts_with(&tex_dir) {
            maybe_strip(&String::from_utf8_lossy(&bytes), true).into_bytes()
        } else {
            bytes
        };
        entries.insert(dest.clone(), bytes);
    }

    // Name the main file, the compiler and the TeX Live year, so arXiv compiles
    // the bundle the way it was verified.
    entries.insert("00README.json".into(), arxiv_readme(&main_name, doc.engine, texlive).into_bytes());

    // 4. The bibliography, already processed. TeX writes and reads it in the
    //    folder it runs in, which is the top of the bundle.
    let bbl = out_dir.join(format!("{}.bbl", doc.name));
    if let Ok(contents) = fs::read(&bbl) {
        check_bbl_format(&String::from_utf8_lossy(&contents), texlive)?;
        entries.insert(format!("{main_stem}.bbl"), contents);
    } else if main_source.contains("\\bibliography{") || main_source.contains("\\addbibresource") {
        shell::warn("the document has a bibliography but no .bbl was produced; arXiv will not be able to build it");
    }

    check_names(&entries)?;
    let size: u64 = entries.values().map(|b| b.len() as u64).sum();
    if size > SIZE_LIMIT {
        shell::warn(format!("the bundle is {}, over arXiv's usual {} limit", human_size(size), human_size(SIZE_LIMIT)));
    }

    // 5. Write the bundle, check it compiles alone, and zip it.
    let pack_dir = project.target_dir().join("arxiv");
    let _lock = filelock::acquire(&pack_dir.join(".quire-lock"), "pack directory")?;
    let staging = pack_dir.join(&doc.name);
    write_tree(&staging, &entries)?;
    if req.verbose {
        for dest in entries.keys() {
            shell::status("Including", dest);
        }
    }

    match resolve_verify(req.verify)? {
        Some(runtime) => verify(project, &pack_dir, &staging, &main_name, doc.engine, Some((runtime, texlive)), req)?,
        None if req.verify == Verify::None => {}
        None => {
            if req.verify == Verify::Auto {
                shell::note(format!(
                    "checking with your own TeX, not arXiv's TeX Live {texlive}; \
                     install Docker or Podman to check against arXiv's"
                ));
            }
            verify(project, &pack_dir, &staging, &main_name, doc.engine, None, req)?;
        }
    }

    let zip_path = pack_dir.join(format!("{}-arxiv.zip", doc.name));
    write_zip(&zip_path, &entries)?;
    let count = entries.len();
    let plural = if count == 1 { "" } else { "s" };
    shell::status("Packed", format!("{count} file{plural} ({}) → {}", human_size(size), project.display(&zip_path)));
    Ok(zip_path)
}

/// arXiv's `00README.json`, naming the top-level file, the compiler and the
/// TeX Live year.
fn arxiv_readme(main: &str, engine: Engine, texlive: u16) -> String {
    let spec = serde_json::json!({
        "spec_version": 1,
        "texlive_version": texlive,
        "process": { "compiler": engine.as_str() },
        "sources": [{ "filename": main, "usage": "toplevel" }],
    });
    format!("{}\n", serde_json::to_string_pretty(&spec).unwrap())
}

/// The biblatex `.bbl` format each TeX Live year on arXiv reads.
fn bbl_format_for(texlive: u16) -> &'static str {
    match texlive {
        2023 => "3.2",
        _ => "3.3",
    }
}

/// A biblatex `.bbl` only works with the biblatex that reads its format, and
/// arXiv uses the uploaded `.bbl` as it is. BibTeX `.bbl` files have no format.
fn check_bbl_format(bbl: &str, texlive: u16) -> Result<()> {
    let Some(rest) = bbl.lines().take(5).find_map(|l| l.split("bbl format version ").nth(1)) else {
        return Ok(());
    };
    let found = rest.split_whitespace().next().unwrap_or_default();
    let wanted = bbl_format_for(texlive);
    if found != wanted {
        bail!(
            "the bibliography is in biblatex .bbl format {found}, but arXiv's TeX Live {texlive} reads format {wanted}, \
             so arXiv would fail on it\n\
             help: build with the biblatex of TeX Live {texlive}, or set `texlive` in [target.arxiv] to the year \
             your biblatex matches (arXiv offers {})",
            ARXIV_TEXLIVE.map(|y| y.to_string()).join(" and ")
        );
    }
    Ok(())
}

/// Docker or Podman, whichever is installed and running.
#[derive(Debug, Clone, Copy)]
struct Runtime(&'static str);

fn container_runtime() -> Option<Runtime> {
    ["docker", "podman"].into_iter().map(Runtime).find(|rt| {
        // `version` fails when the daemon (or Podman machine) isn't running.
        Command::new(rt.0)
            .args(["version", "--format", "{{.Server.Version}}"])
            .output()
            .is_ok_and(|o| o.status.success())
    })
}

/// The container runtime to verify with, or `None` to verify locally (or not at all).
fn resolve_verify(verify: Verify) -> Result<Option<Runtime>> {
    Ok(match verify {
        Verify::None | Verify::Local => None,
        Verify::Auto => container_runtime(),
        Verify::Arxiv => Some(container_runtime().ok_or_else(|| {
            anyhow!(
                "--verify arxiv needs Docker or Podman, and neither is running\n\
                 help: install and start one, or use --verify local to check with your own TeX"
            )
        })?),
    })
}

/// The TeX Live image for a year. The `historic` images are the final state of
/// each year's TeX Live, close to (but not exactly) the tree arXiv froze.
fn texlive_image(texlive: u16) -> String {
    std::env::var("QUIRE_ARXIV_IMAGE").unwrap_or_else(|_| format!("texlive/texlive:TL{texlive}-historic"))
}

/// `docker run` arguments that compile `main_name` in `scratch` inside `image`,
/// without network access, as the current user.
fn container_args(scratch: &Path, image: &str, engine: Engine, main_name: &str) -> Vec<String> {
    let mut args: Vec<String> = vec!["run".into(), "--rm".into(), "--network".into(), "none".into()];
    args.push("--mount".into());
    args.push(format!("type=bind,source={},target=/work", scratch.display()));
    args.extend(["--workdir".into(), "/work".into()]);
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        if let Ok(meta) = fs::metadata(scratch) {
            args.extend(["--user".into(), format!("{}:{}", meta.uid(), meta.gid())]);
        }
    }
    for (var, value) in diagnostics::LOG_ENV {
        args.extend(["--env".into(), format!("{var}={value}")]);
    }
    args.push(image.into());
    args.extend(
        [
            "latexmk",
            engine.latexmk_flag(),
            "-interaction=nonstopmode",
            "-halt-on-error",
            "-file-line-error",
            "-bibtex-",
        ]
        .map(String::from),
    );
    args.push(main_name.into());
    args
}

/// Inputs listed in a recorder (`.fls`) file, made absolute, in first-seen order.
pub fn parse_fls(fls: &str) -> Vec<PathBuf> {
    fls_entries(fls, "INPUT ")
}

/// Files a recorder (`.fls`) file says TeX wrote, made absolute.
pub fn parse_fls_outputs(fls: &str) -> Vec<PathBuf> {
    fls_entries(fls, "OUTPUT ")
}

fn fls_entries(fls: &str, kind: &str) -> Vec<PathBuf> {
    let mut pwd = PathBuf::new();
    let mut seen = BTreeSet::new();
    let mut out = Vec::new();
    for line in fls.lines() {
        if let Some(dir) = line.strip_prefix("PWD ") {
            pwd = PathBuf::from(dir.trim());
        } else if let Some(file) = line.strip_prefix(kind) {
            let file = PathBuf::from(file.trim());
            let absolute = if file.is_absolute() { file } else { pwd.join(file) };
            if seen.insert(absolute.clone()) {
                out.push(absolute);
            }
        }
    }
    out
}

fn add_file(files: &mut BTreeMap<String, PathBuf>, dest: String, src: PathBuf) -> Result<()> {
    if let Some(existing) = files.get(&dest)
        && *existing != src
    {
        bail!(
            "two files would both be packed as `{dest}`:\n  {}\n  {}\nhelp: rename one of them",
            existing.display(),
            src.display()
        );
    }
    files.insert(dest, src);
    Ok(())
}

/// The user's personal TeX tree (`TEXMFHOME`), if kpsewhich reports one.
fn personal_tex_tree() -> Option<PathBuf> {
    let out = Command::new("kpsewhich").arg("-var-value=TEXMFHOME").output().ok()?;
    let text = String::from_utf8_lossy(&out.stdout).trim().to_string();
    if text.is_empty() {
        return None;
    }
    normalize(Path::new(&text)).ok()
}

/// Files a document author might have written or copied in (as opposed to
/// fonts, font maps and format files, which always come from the distribution).
fn has_source_extension(path: &Path) -> bool {
    const SOURCES: [&str; 14] =
        ["tex", "sty", "cls", "clo", "def", "cfg", "ldf", "bst", "bib", "pdf", "png", "jpg", "jpeg", "eps"];
    path.extension().is_some_and(|e| SOURCES.iter().any(|s| e.eq_ignore_ascii_case(s)))
}

/// Of `paths`, those the TeX distribution does not provide. A file counts as
/// provided when kpsewhich, run without quire's search path and outside the
/// project, resolves its name to that same file. If kpsewhich is unavailable,
/// nothing can be checked and nothing is reported.
fn not_in_distribution(paths: &[PathBuf]) -> Vec<PathBuf> {
    if paths.is_empty() {
        return Vec::new();
    }
    let Ok(neutral) = tempfile::tempdir() else { return Vec::new() };
    let mut cmd = Command::new("kpsewhich");
    cmd.current_dir(neutral.path()).env_remove("TEXINPUTS").env_remove("BIBINPUTS").env_remove("BSTINPUTS");
    for path in paths {
        cmd.arg(path.file_name().unwrap());
    }
    let Ok(out) = cmd.output() else { return Vec::new() };
    let found: BTreeSet<PathBuf> =
        String::from_utf8_lossy(&out.stdout).lines().filter_map(|l| normalize(Path::new(l.trim())).ok()).collect();
    paths.iter().filter(|p| !found.contains(*p)).cloned().collect()
}

/// File names given to `\includegraphics`.
fn included_graphics(source: &str) -> Vec<String> {
    let text = compile::strip_comments(source);
    let mut out = Vec::new();
    let mut rest = text.as_str();
    while let Some(i) = rest.find("\\includegraphics") {
        rest = &rest[i + "\\includegraphics".len()..];
        let mut tail = rest.trim_start().strip_prefix('*').unwrap_or(rest.trim_start()).trim_start();
        if tail.starts_with('[') {
            match tail.find(']') {
                Some(j) => tail = tail[j + 1..].trim_start(),
                None => continue,
            }
        }
        if let Some(arg) = tail.strip_prefix('{')
            && let Some(end) = arg.find('}')
        {
            out.push(arg[..end].trim().to_string());
        }
    }
    out
}

fn find_graphic(tex_dir: &Path, name: &str) -> Option<PathBuf> {
    let base = tex_dir.join(name);
    let candidates = std::iter::once(base.clone())
        .chain(IMAGE_EXTENSIONS.iter().map(|ext| base.with_extension(ext)))
        .chain(IMAGE_EXTENSIONS.iter().map(|ext| PathBuf::from(format!("{}.{ext}", base.display()))));
    candidates.filter(|p| p.is_file()).find_map(|p| normalize(&p).ok().filter(|p| p.starts_with(tex_dir)))
}

fn walk(dir: &Path) -> Result<Vec<PathBuf>> {
    let mut out = Vec::new();
    for entry in fs::read_dir(dir).with_context(|| format!("failed to read `{}`", dir.display()))? {
        let path = entry?.path();
        if path.is_dir() {
            out.extend(walk(&path)?);
        } else {
            out.push(path);
        }
    }
    out.sort();
    Ok(out)
}

/// Inline `\input{...}` and `\include{...}` of files under the folder TeX runs
/// in (`tex_dir`). Paths are relative to it, as TeX sees them.
pub fn flatten(tex_dir: &Path, source: &str, inlined: &mut BTreeSet<String>, depth: usize) -> Result<String> {
    if depth > 20 {
        bail!("\\input files are nested more than 20 levels deep (a cycle?)");
    }
    let mut out = String::with_capacity(source.len());
    for line in source.split_inclusive('\n') {
        let code_end = comment_start(line);
        let mut rest = line;
        let mut consumed = 0;
        loop {
            let found = ["\\input{", "\\include{"]
                .iter()
                .filter_map(|pat| rest.find(pat).map(|i| (i, *pat)))
                .min_by_key(|(i, _)| *i)
                .filter(|(i, _)| consumed + i < code_end);
            let Some((i, pat)) = found else { break };
            let arg_start = i + pat.len();
            let Some(len) = rest[arg_start..].find('}') else { break };
            let name = rest[arg_start..arg_start + len].trim();
            let Some((path, dest)) = resolve_input(tex_dir, name) else {
                // Not a project file (e.g. from a package): leave the command alone.
                out.push_str(&rest[..arg_start + len + 1]);
                consumed += arg_start + len + 1;
                rest = &rest[arg_start + len + 1..];
                continue;
            };
            let content = fs::read_to_string(&path).with_context(|| format!("failed to read `{}`", path.display()))?;
            let flattened = flatten(tex_dir, &content, inlined, depth + 1)?;
            // Drop the file's final newline so no blank line (= paragraph break)
            // appears, unless its last line ends in a comment that would swallow
            // the rest of this line.
            let mut content = flattened.strip_suffix('\n').unwrap_or(&flattened).to_string();
            let last_line = content.rsplit('\n').next().unwrap_or("");
            if comment_start(last_line) < last_line.len() {
                content.push('\n');
            }
            inlined.insert(dest);
            out.push_str(&rest[..i]);
            if pat == "\\include{" {
                out.push_str("\\clearpage\n");
                out.push_str(&content);
                out.push_str("\n\\clearpage");
            } else {
                out.push_str(&content);
            }
            consumed += arg_start + len + 1;
            rest = &rest[arg_start + len + 1..];
        }
        out.push_str(rest);
    }
    Ok(out)
}

fn resolve_input(tex_dir: &Path, name: &str) -> Option<(PathBuf, String)> {
    let direct = tex_dir.join(name);
    let path = if direct.is_file() { direct } else { tex_dir.join(format!("{name}.tex")) };
    let path = normalize(&path).ok()?;
    let dest = tex_path(path.strip_prefix(tex_dir).ok()?);
    Some((path, dest))
}

/// Names of verbatim-like environments a document defines: with listings
/// (`\lstnewenvironment`), fancyvrb (`\DefineVerbatimEnvironment`), minted
/// (`\newminted`, `\newminted[name]`) and tcolorbox (`\newtcblisting`).
fn custom_verbatim_envs(sources: &[String]) -> Vec<String> {
    let mut names = Vec::new();
    for source in sources {
        let text = compile::strip_comments(source);
        for command in ["\\lstnewenvironment", "\\DefineVerbatimEnvironment", "\\newtcblisting", "\\NewTCBListing"] {
            for (at, _) in text.match_indices(command) {
                if let Some(name) = braced(text[at + command.len()..].trim_start().trim_start_matches('*')) {
                    names.push(name.to_string());
                }
            }
        }
        for (at, _) in text.match_indices("\\newminted") {
            let rest = &text[at + "\\newminted".len()..];
            // Only `\newminted` itself, not `\newmintedfile` or `\newmintinline`.
            if rest.starts_with(|c: char| c.is_ascii_alphabetic()) {
                continue;
            }
            let rest = rest.trim_start();
            let name = match rest.strip_prefix('[') {
                Some(opt) => opt.find(']').map(|end| opt[..end].trim().to_string()),
                None => braced(rest).map(|lang| format!("{lang}code")),
            };
            if let Some(name) = name.filter(|n| !n.is_empty()) {
                names.push(format!("{name}*"));
                names.push(name);
            }
        }
    }
    names
}

/// The contents of a `{...}` group at the start of `text` (no nesting).
fn braced(text: &str) -> Option<&str> {
    let rest = text.strip_prefix('{')?;
    Some(rest[..rest.find('}')?].trim())
}

/// Remove comments the way arXiv's own cleaner does. A trailing `% ...` becomes
/// `%`, so the end-of-line space stays suppressed; lines that are only a comment
/// go away; `comment` environments are dropped. `\verb`, `\url`, `\href` and
/// verbatim-like environments keep their `%`.
pub fn strip_tex_comments(source: &str) -> String {
    strip_comments_keeping(source, &[])
}

/// [`strip_tex_comments`], also keeping `%` inside the environments `extra_envs`.
fn strip_comments_keeping(source: &str, extra_envs: &[String]) -> String {
    let mut out = String::with_capacity(source.len());
    let mut verbatim_end: Option<String> = None;
    let mut in_comment_env = false;
    for line in source.split_inclusive('\n') {
        let (body, newline) = match line.strip_suffix('\n') {
            Some(b) => (b.strip_suffix('\r').unwrap_or(b), "\n"),
            None => (line, ""),
        };
        if in_comment_env {
            if body.contains("\\end{comment}") {
                in_comment_env = false;
            }
            continue;
        }
        if let Some(end) = &verbatim_end {
            if body.contains(end.as_str()) {
                verbatim_end = None;
            }
            out.push_str(body);
            out.push_str(newline);
            continue;
        }
        let trimmed = body.trim_start();
        if trimmed.starts_with("\\begin{comment}") {
            in_comment_env = !trimmed.contains("\\end{comment}");
            continue;
        }
        if trimmed.starts_with('%') {
            continue;
        }
        let stripped = strip_line(body);
        for env in VERBATIM_ENVS.iter().copied().chain(extra_envs.iter().map(String::as_str)) {
            if stripped.contains(&format!("\\begin{{{env}}}")) && !stripped.contains(&format!("\\end{{{env}}}")) {
                verbatim_end = Some(format!("\\end{{{env}}}"));
                // The rest of this line is literal too.
                out.push_str(body);
                out.push_str(newline);
                break;
            }
        }
        if verbatim_end.is_some() {
            continue;
        }
        out.push_str(&stripped);
        out.push_str(newline);
    }
    out
}

fn strip_line(line: &str) -> String {
    let chars: Vec<char> = line.chars().collect();
    let mut out = String::with_capacity(line.len());
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        if c == '\\' {
            let word: String = chars[i + 1..].iter().take_while(|c| c.is_ascii_alphabetic()).collect();
            if VERBATIM_COMMANDS.contains(&word.as_str())
                && let Some(end) = verbatim_argument_end(&chars, i + 1 + word.len(), &word)
            {
                out.extend(&chars[i..end]);
                i = end;
                continue;
            }
            if (word == "url" || word == "href") && chars.get(i + 1 + word.len()) == Some(&'{') {
                // Copy the braced argument, where % is literal.
                let start = i + 1 + word.len();
                let mut depth = 0;
                let mut end = chars.len();
                for (k, &ch) in chars.iter().enumerate().skip(start) {
                    match ch {
                        '{' => depth += 1,
                        '}' => {
                            depth -= 1;
                            if depth == 0 {
                                end = k + 1;
                                break;
                            }
                        }
                        _ => {}
                    }
                }
                out.extend(&chars[i..end]);
                i = end;
                continue;
            }
            // Any other escape, including \% and \\.
            out.extend(&chars[i..(i + 2).min(chars.len())]);
            i += 2;
            continue;
        }
        if c == '%' {
            out.push('%');
            break;
        }
        out.push(c);
        i += 1;
    }
    out
}

/// Where the verbatim argument of `\\verb`-like command `word` ends, given the
/// index just after the command name: past an optional `*`, `[options]` and,
/// for `\\mintinline`, the `{language}`, the argument is either `{...}` or
/// delimited by a repeated character. `None` if it does not end on this line.
fn verbatim_argument_end(chars: &[char], mut j: usize, word: &str) -> Option<usize> {
    if chars.get(j) == Some(&'*') {
        j += 1;
    }
    if word != "verb" && chars.get(j) == Some(&'[') {
        j += chars[j..].iter().position(|&c| c == ']')? + 1;
    }
    if word == "mintinline" {
        if chars.get(j) != Some(&'{') {
            return None;
        }
        j += chars[j..].iter().position(|&c| c == '}')? + 1;
    }
    let delim = *chars.get(j)?;
    if delim.is_whitespace() {
        return None;
    }
    // For `\verb`, `{` is a delimiter like any other; the others also take `{...}`.
    let close = if delim == '{' && word != "verb" { '}' } else { delim };
    let len = chars[j + 1..].iter().position(|&c| c == close)?;
    Some(j + 1 + len + 1)
}

/// arXiv accepts only these characters in file names.
fn check_names(entries: &BTreeMap<String, Vec<u8>>) -> Result<()> {
    let bad: Vec<&String> = entries
        .keys()
        .filter(|name| !name.chars().all(|c| c.is_ascii_alphanumeric() || "_+-.,=/".contains(c)))
        .collect();
    if !bad.is_empty() {
        let list: Vec<String> = bad.iter().map(|n| format!("  {n}")).collect();
        bail!("arXiv only accepts letters, digits and `_ + - . , = /` in file names; rename:\n{}", list.join("\n"));
    }
    Ok(())
}

fn write_tree(dir: &Path, entries: &BTreeMap<String, Vec<u8>>) -> Result<()> {
    if dir.exists() {
        fs::remove_dir_all(dir).with_context(|| format!("failed to clear `{}`", dir.display()))?;
    }
    for (dest, bytes) in entries {
        let path = dir.join(dest);
        fs::create_dir_all(path.parent().unwrap())?;
        fs::write(&path, bytes).with_context(|| format!("failed to write `{}`", path.display()))?;
    }
    Ok(())
}

/// Compile the bundle in a scratch copy with no access to the dependencies,
/// the way arXiv will: no search path, and the shipped `.bbl` instead of
/// BibTeX or Biber. With a container runtime, it compiles inside the TeX Live
/// image for the year arXiv will use.
fn verify(
    project: &Project,
    pack_dir: &Path,
    staging: &Path,
    main_name: &str,
    engine: Engine,
    container: Option<(Runtime, u16)>,
    req: &PackRequest,
) -> Result<()> {
    let scratch = pack_dir.join("verify");
    let entries: BTreeMap<String, Vec<u8>> = walk(staging)?
        .into_iter()
        .map(|p| {
            let dest = tex_path(p.strip_prefix(staging).unwrap());
            fs::read(&p).map(|b| (dest, b))
        })
        .collect::<std::io::Result<_>>()?;
    write_tree(&scratch, &entries)?;

    let output = match container {
        Some((runtime, texlive)) => {
            let image = texlive_image(texlive);
            let present =
                Command::new(runtime.0).args(["image", "inspect", &image]).output().is_ok_and(|o| o.status.success());
            if !present {
                shell::status("Pulling", format!("{image} (about 2.5 GB, only the first time)"));
                let pulled = Command::new(runtime.0).args(["pull", &image]).status();
                if !pulled.is_ok_and(|s| s.success()) {
                    bail!("could not download `{image}` with {}", runtime.0);
                }
            }
            shell::status("Verifying", format!("the bundle compiles with arXiv's TeX Live {texlive} ({image})"));
            Command::new(runtime.0)
                .args(container_args(&normalize(&scratch)?, &image, engine, main_name))
                .output()
                .with_context(|| format!("failed to run {}", runtime.0))?
        }
        None => {
            shell::status("Verifying", "the bundle compiles on its own");
            // Hide the personal TeX folder (TeX Live; MiKTeX ignores this),
            // which arXiv doesn't have either.
            let no_home = pack_dir.join("verify-texmfhome");
            fs::create_dir_all(&no_home)?;
            Command::new("latexmk")
                .current_dir(&scratch)
                .env("TEXMFHOME", &no_home)
                .arg(engine.latexmk_flag())
                .args(["-interaction=nonstopmode", "-halt-on-error", "-file-line-error", "-bibtex-"])
                .arg(main_name)
                .envs(diagnostics::LOG_ENV)
                .env_remove("TEXINPUTS")
                .env_remove("BIBINPUTS")
                .env_remove("BSTINPUTS")
                .output()
                .context("failed to run latexmk")?
        }
    };
    if !output.status.success() {
        let stem = Path::new(main_name).file_stem().unwrap().to_string_lossy().to_string();
        let log_path = scratch.join(format!("{stem}.log"));
        let log = fs::read_to_string(&log_path).unwrap_or_default();
        for mut error in diagnostics::parse_errors(&log).into_iter().take(5) {
            error.resolve_file(&scratch);
            req.reporter.diagnostic("arxiv-bundle", "arxiv", &error);
        }
        shell::note(format!("bundle log: {}", project.display(&log_path)));
        if fs::metadata(&log_path).is_err() {
            // TeX never ran (e.g. the container did not start): show why.
            let text = String::from_utf8_lossy(&output.stderr);
            let lines: Vec<&str> = text.lines().collect();
            for line in &lines[lines.len().saturating_sub(15)..] {
                eprintln!("  {line}");
            }
        }
        bail!(
            "the arXiv bundle does not compile on its own\n\
             help: a file may be missing (add it with `include` in [target.arxiv]), or a package may differ in \
             arXiv's TeX Live; use --verify none to skip this check"
        );
    }
    Ok(())
}

/// A zip with sorted entries and fixed timestamps, so the same sources always
/// give the same bytes.
fn write_zip(path: &Path, entries: &BTreeMap<String, Vec<u8>>) -> Result<()> {
    let tmp = path.with_extension("zip.tmp");
    let file = File::create(&tmp).with_context(|| format!("failed to create `{}`", tmp.display()))?;
    let mut zip = ZipWriter::new(file);
    let options = SimpleFileOptions::default()
        .compression_method(CompressionMethod::Deflated)
        .last_modified_time(DateTime::default())
        .unix_permissions(0o644);
    for (dest, bytes) in entries {
        zip.start_file(dest.as_str(), options)?;
        zip.write_all(bytes)?;
    }
    zip.finish()?;
    fs::rename(&tmp, path).with_context(|| format!("failed to write `{}`", path.display()))?;
    Ok(())
}

fn human_size(bytes: u64) -> String {
    if bytes >= 1024 * 1024 {
        format!("{:.1} MB", bytes as f64 / (1024.0 * 1024.0))
    } else {
        format!("{:.1} KB", bytes as f64 / 1024.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn strips_comments_like_arxiv() {
        let src = r"\documentclass{article}
% a full-line comment
\newcommand\x{a}% trailing
50\% done % but this goes
\url{http://a.b/%20c} and \verb|%x| stay
\begin{comment}
secret
\end{comment}
\begin{verbatim}
% literal
\end{verbatim}
\\% after a line break
";
        let out = strip_tex_comments(src);
        assert_eq!(
            out,
            r"\documentclass{article}
\newcommand\x{a}%
50\% done %
\url{http://a.b/%20c} and \verb|%x| stay
\begin{verbatim}
% literal
\end{verbatim}
\\%
"
        );
    }

    #[test]
    fn keeps_percent_in_listings_and_inline_code() {
        let src = r#"\lstnewenvironment{py}{}{}
\newminted{python}{}
\begin{py}
print('%d' % x)  # not a comment
\end{py}
\begin{pythoncode}
'%s' % y
\end{pythoncode}
Use \lstinline|a % b| or \lstinline{c % d} or \mintinline{c}{printf(\"%d\")}. % gone
\verb+%+ % gone
"#;
        let envs = custom_verbatim_envs(&[src.to_string()]);
        assert!(envs.contains(&"py".to_string()) && envs.contains(&"pythoncode".to_string()), "{envs:?}");
        let out = strip_comments_keeping(src, &envs);
        assert!(out.contains("print('%d' % x)  # not a comment"), "{out}");
        assert!(out.contains("'%s' % y"), "{out}");
        assert!(
            out.contains(
                r#"\lstinline|a % b| or \lstinline{c % d} or \mintinline{c}{printf(\"%d\")}. %
"#
            ),
            "{out}"
        );
        assert!(out.contains("\\verb+%+ %\n"), "{out}");
        assert!(!out.contains("gone"), "{out}");
    }

    #[test]
    fn parses_recorder_files() {
        let fls = "PWD /proj/src\nINPUT ./main.tex\nINPUT main.tex\nOUTPUT /proj/target/x.log\nINPUT /usr/share/a.sty\nINPUT /usr/share/a.sty\n";
        let inputs = parse_fls(fls);
        // `./main.tex` and `main.tex` are the same path; duplicates collapse.
        assert_eq!(inputs.len(), 2);
        assert_eq!(inputs[0], Path::new("/proj/src").join("main.tex"));
        assert!(inputs[1].ends_with("a.sty"));
    }

    #[test]
    fn finds_included_graphics() {
        let src = r"\includegraphics[width=\linewidth]{figs/plot}
% \includegraphics{commented}
\includegraphics*{logo.png}";
        assert_eq!(included_graphics(src), vec!["figs/plot", "logo.png"]);
    }

    #[test]
    fn flattens_inputs_and_includes() {
        let dir = tempfile::tempdir().unwrap();
        let tex_dir = normalize(dir.path()).unwrap();
        fs::create_dir_all(tex_dir.join("ch")).unwrap();
        fs::write(tex_dir.join("ch/one.tex"), "One \\input{ch/two}\n").unwrap();
        fs::write(tex_dir.join("ch/two.tex"), "Two").unwrap();
        fs::write(tex_dir.join("ch/three.tex"), "Three\n").unwrap();
        let mut inlined = BTreeSet::new();
        let out = flatten(
            &tex_dir,
            "A\n\\input{ch/one}\n% \\input{ch/two}\n\\include{ch/three}\n\\input{tikzlibrary}\n",
            &mut inlined,
            0,
        )
        .unwrap();
        assert_eq!(out, "A\nOne Two\n% \\input{ch/two}\n\\clearpage\nThree\n\\clearpage\n\\input{tikzlibrary}\n");
        assert_eq!(inlined.into_iter().collect::<Vec<_>>(), vec!["ch/one.tex", "ch/three.tex", "ch/two.tex"]);
    }

    #[test]
    fn readme_pins_the_texlive_year() {
        let readme: serde_json::Value =
            serde_json::from_str(&arxiv_readme("paper.tex", Engine::Xelatex, 2023)).unwrap();
        assert_eq!(readme["texlive_version"], 2023);
        assert_eq!(readme["process"]["compiler"], "xelatex");
        assert_eq!(readme["sources"][0]["filename"], "paper.tex");
    }

    #[test]
    fn biblatex_bbl_must_match_the_year() {
        let bbl = |v: &str| {
            format!("% $ biblatex auxiliary file $\n% $ biblatex bbl format version {v} $\n% Do not modify\n")
        };
        assert!(check_bbl_format(&bbl("3.3"), 2025).is_ok());
        assert!(check_bbl_format(&bbl("3.2"), 2023).is_ok());
        let err = check_bbl_format(&bbl("3.3"), 2023).unwrap_err().to_string();
        assert!(err.contains("format 3.3") && err.contains("TeX Live 2023 reads format 3.2"), "{err}");
        assert!(check_bbl_format(&bbl("3.4"), 2025).is_err());
        // BibTeX output has no format line.
        assert!(check_bbl_format("\\begin{thebibliography}{1}\n\\bibitem{a} A.\n", 2025).is_ok());
    }

    #[test]
    fn container_runs_latexmk_offline_in_the_bundle() {
        let args =
            container_args(Path::new("/tmp/verify"), "texlive/texlive:TL2025-historic", Engine::Pdflatex, "paper.tex");
        let text = args.join(" ");
        assert!(
            text.starts_with(
                "run --rm --network none --mount type=bind,source=/tmp/verify,target=/work --workdir /work"
            ),
            "{text}"
        );
        assert!(text.contains("texlive/texlive:TL2025-historic latexmk -pdf "), "{text}");
        assert!(text.contains("-bibtex-") && text.ends_with(" paper.tex"), "{text}");
        assert!(text.contains("--env max_print_line=10000"), "{text}");
    }

    #[test]
    fn rejects_bad_names() {
        let mut entries = BTreeMap::new();
        entries.insert("ok/fig-1.png".to_string(), vec![]);
        assert!(check_names(&entries).is_ok());
        entries.insert("my figure.png".to_string(), vec![]);
        assert!(check_names(&entries).unwrap_err().to_string().contains("my figure.png"));
    }
}
