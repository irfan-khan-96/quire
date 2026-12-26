//! End-to-end tests of the `quire` binary. Tests that need git or latexmk skip
//! themselves when the tool is not installed.

use std::fs;
use std::path::Path;
use std::process::{Command, Output};

use tempfile::TempDir;

fn quire(dir: &Path, home: &Path, args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_quire"))
        .current_dir(dir)
        .env("QUIRE_HOME", home)
        .args(args)
        .output()
        .expect("run quire")
}

fn ok(out: &Output) -> String {
    let text = format!("{}{}", String::from_utf8_lossy(&out.stdout), String::from_utf8_lossy(&out.stderr));
    assert!(out.status.success(), "quire failed:\n{text}");
    text
}

fn has(tool: &str) -> bool {
    let found = Command::new(tool).arg("--version").output().is_ok();
    if !found && tool == "latexmk" {
        assert!(
            std::env::var("QUIRE_REQUIRE_TEX").unwrap_or_default().is_empty(),
            "QUIRE_REQUIRE_TEX is set but latexmk is missing"
        );
    }
    found
}

/// Whether latexmk and `tool` (an engine such as `xelatex`, or `biber`) can
/// be used. In CI, `QUIRE_REQUIRE_TOOLS` lists the tools that are installed,
/// so their tests must run, not skip.
fn has_tex_tool(tool: &str) -> bool {
    let found = has("latexmk") && Command::new(tool).arg("--version").output().is_ok();
    if !found {
        let required = std::env::var("QUIRE_REQUIRE_TOOLS").unwrap_or_default();
        assert!(
            !required.split(',').any(|t| t.trim() == tool),
            "QUIRE_REQUIRE_TOOLS lists {tool}, but it or latexmk is missing"
        );
    }
    found
}

fn git(dir: &Path, args: &[&str]) {
    let status = Command::new("git")
        .current_dir(dir)
        .args(["-c", "user.name=t", "-c", "user.email=t@example.com", "-c", "core.autocrlf=false"])
        .args(args)
        .output()
        .unwrap()
        .status;
    assert!(status.success(), "git {args:?} failed");
}

fn file_url(path: &Path) -> String {
    let p = path.to_string_lossy().replace('\\', "/");
    if p.starts_with('/') { format!("file://{p}") } else { format!("file:///{p}") }
}

/// A folder of shared styles, `macros/tex/macros.sty`, defining `\macroshello`.
fn style_folder(tmp: &Path) {
    let tex = tmp.join("macros/tex");
    fs::create_dir_all(&tex).unwrap();
    fs::write(tex.join("macros.sty"), "\\ProvidesPackage{macros}\n\\newcommand\\macroshello{Hello from macros!}\n")
        .unwrap();
}

#[test]
fn new_creates_a_valid_project() {
    let tmp = TempDir::new().unwrap();
    ok(&quire(tmp.path(), tmp.path(), &["new", "paper", "--vcs", "none"]));
    let manifest = fs::read_to_string(tmp.path().join("paper/quire.toml")).unwrap();
    assert!(manifest.contains("name = \"paper\""));
    assert!(tmp.path().join("paper/src/paper.tex").is_file());

    let again = quire(tmp.path(), tmp.path(), &["new", "paper"]);
    assert!(!again.status.success());
}

#[test]
fn clean_only_removes_build_output() {
    let tmp = TempDir::new().unwrap();
    ok(&quire(tmp.path(), tmp.path(), &["new", "paper", "--vcs", "none"]));
    let dir = tmp.path().join("paper");
    fs::create_dir_all(dir.join("target/dev")).unwrap();
    fs::create_dir_all(dir.join("keep")).unwrap();

    let absolute = dir.join("keep").to_string_lossy().to_string();
    for profile in ["../keep", "..", &absolute] {
        let out = quire(&dir, tmp.path(), &["clean", "--profile", profile]);
        assert!(!out.status.success(), "`clean --profile {profile}` was accepted");
    }
    assert!(dir.join("keep").is_dir() && dir.join("src/paper.tex").is_file());

    ok(&quire(&dir, tmp.path(), &["clean", "--profile", "dev"]));
    assert!(!dir.join("target/dev").exists());
}

#[test]
fn git_urls_cannot_pass_options_to_git() {
    if !has("git") {
        return;
    }
    let tmp = TempDir::new().unwrap();
    ok(&quire(tmp.path(), tmp.path(), &["new", "paper", "--vcs", "none"]));
    let dir = tmp.path().join("paper");
    let out = quire(&dir, tmp.path(), &["add", "x", "--git=--upload-pack=touch pwned"]);
    assert!(!out.status.success());

    // Also when the URL is written into quire.toml by hand.
    let manifest = fs::read_to_string(dir.join("quire.toml")).unwrap();
    let edited = manifest.replace("[dependencies]", "[dependencies]\nx = { git = \"--upload-pack=touch pwned\" }");
    fs::write(dir.join("quire.toml"), edited).unwrap();
    let out = quire(&dir, tmp.path(), &["fetch"]);
    assert!(!out.status.success());
    assert!(String::from_utf8_lossy(&out.stderr).contains("start with `-`"));
    assert!(!dir.join("pwned").exists(), "git ran a command from the URL");
}

#[test]
fn init_names_awkward_folders_and_ignores_target() {
    let tmp = TempDir::new().unwrap();
    let dir = tmp.path().join("my paper v2.1");
    fs::create_dir_all(&dir).unwrap();
    fs::write(dir.join(".gitignore"), "*.aux").unwrap();
    ok(&quire(&dir, tmp.path(), &["init", "--vcs", "none"]));
    assert!(fs::read_to_string(dir.join("quire.toml")).unwrap().contains("name = \"my-paper-v2-1\""));
    assert_eq!(fs::read_to_string(dir.join(".gitignore")).unwrap(), "*.aux\n/target/\n");
}

#[test]
fn add_path_from_a_subfolder_stays_relative() {
    let tmp = TempDir::new().unwrap();
    style_folder(tmp.path());
    ok(&quire(tmp.path(), tmp.path(), &["new", "paper", "--vcs", "none"]));
    let doc = tmp.path().join("paper");
    ok(&quire(&doc.join("src"), tmp.path(), &["add", "macros", "--path", "../../macros"]));
    let manifest = fs::read_to_string(doc.join("quire.toml")).unwrap();
    assert!(manifest.contains("macros = { path = \"../macros\" }"), "{manifest}");
}

#[test]
fn locked_errors_put_help_on_its_own_line() {
    let tmp = TempDir::new().unwrap();
    ok(&quire(tmp.path(), tmp.path(), &["new", "paper", "--vcs", "none"]));
    let dir = tmp.path().join("paper");
    let manifest = fs::read_to_string(dir.join("quire.toml")).unwrap();
    let edited = manifest.replace("[dependencies]", "[dependencies]\nx = { git = \"https://example.invalid/x.git\" }");
    fs::write(dir.join("quire.toml"), edited).unwrap();
    let out = quire(&dir, tmp.path(), &["fetch", "--locked"]);
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(stderr.contains("--locked was given\nhelp: run `quire fetch`"), "{stderr}");
}

#[test]
fn settings_removed_in_0_2_are_explained() {
    let tmp = TempDir::new().unwrap();
    ok(&quire(tmp.path(), tmp.path(), &["new", "paper", "--vcs", "none"]));
    let dir = tmp.path().join("paper");
    let manifest = fs::read_to_string(dir.join("quire.toml")).unwrap();

    // Entries that never had an effect are ignored with a warning, and the
    // dependencies of a dependency are named, not followed.
    style_folder(tmp.path());
    fs::write(
        tmp.path().join("macros/quire.toml"),
        "[package]\nname = \"m\"\n[dependencies]\nbase = { path = \"../b\" }\n",
    )
    .unwrap();
    let old = "[dependencies]\nsiunitx = \"*\"\nmacros = { path = \"../macros\" }";
    fs::write(dir.join("quire.toml"), manifest.replacen("[dependencies]", old, 1)).unwrap();
    let out = ok(&quire(&dir, tmp.path(), &["fetch"]));
    assert!(out.contains("ignoring dependency `siunitx`"), "{out}");
    assert!(out.contains("add them to your quire.toml: `base`"), "{out}");
    assert!(out.contains("macros — path"), "{out}");

    // `quire add` with neither --path nor --git says why it is not needed.
    let add = quire(&dir, tmp.path(), &["add", "siunitx"]);
    assert!(!add.status.success());
    assert!(String::from_utf8_lossy(&add.stderr).contains("just use \\usepackage{siunitx}"));

    // [package] changed what TeX finds, so it is an error.
    fs::write(dir.join("quire.toml"), format!("{manifest}\n[package]\nname = \"x\"\nversion = \"1\"\n")).unwrap();
    let out = quire(&dir, tmp.path(), &["build"]);
    assert!(!out.status.success());
    assert!(String::from_utf8_lossy(&out.stderr).contains("[package] is not supported since quire 0.2"));
}

#[test]
fn failed_add_leaves_manifest_unchanged() {
    let tmp = TempDir::new().unwrap();
    ok(&quire(tmp.path(), tmp.path(), &["new", "paper", "--vcs", "none"]));
    let dir = tmp.path().join("paper");
    let before = fs::read_to_string(dir.join("quire.toml")).unwrap();
    let out = quire(&dir, tmp.path(), &["add", "missing", "--path", "../does-not-exist"]);
    assert!(!out.status.success());
    assert_eq!(fs::read_to_string(dir.join("quire.toml")).unwrap(), before);
}

#[test]
fn git_dependencies_are_locked_and_updated() {
    if !has("git") {
        eprintln!("skipping: git not installed");
        return;
    }
    let tmp = TempDir::new().unwrap();
    let home = tmp.path().join("home");
    style_folder(tmp.path());
    let pkg = tmp.path().join("macros");
    git(&pkg, &["init", "-q"]);
    git(&pkg, &["add", "-A"]);
    git(&pkg, &["commit", "-qm", "one"]);

    ok(&quire(tmp.path(), &home, &["new", "paper", "--vcs", "none"]));
    let doc = tmp.path().join("paper");
    ok(&quire(&doc, &home, &["add", "macros", "--git", &file_url(&pkg)]));
    let lock = fs::read_to_string(doc.join("quire.lock")).unwrap();
    assert!(lock.contains("name = \"macros\""));
    let first_rev = lock.lines().find(|l| l.starts_with("rev")).unwrap().to_string();

    // A new upstream commit does not move the lock...
    fs::write(pkg.join("tex/extra.sty"), "\\ProvidesPackage{extra}\n").unwrap();
    git(&pkg, &["add", "-A"]);
    git(&pkg, &["commit", "-qm", "two"]);
    ok(&quire(&doc, &home, &["fetch"]));
    assert!(fs::read_to_string(doc.join("quire.lock")).unwrap().contains(&first_rev));

    // ...until `quire update`.
    ok(&quire(&doc, &home, &["update"]));
    assert!(!fs::read_to_string(doc.join("quire.lock")).unwrap().contains(&first_rev));

    // Removing the dependency prunes it from the lockfile.
    ok(&quire(&doc, &home, &["remove", "macros"]));
    assert!(!fs::read_to_string(doc.join("quire.lock")).unwrap().contains("macros"));
}

#[test]
fn builds_with_a_path_dependency() {
    if !has("latexmk") {
        eprintln!("skipping: latexmk not installed");
        return;
    }
    let tmp = TempDir::new().unwrap();
    style_folder(tmp.path());
    ok(&quire(tmp.path(), tmp.path(), &["new", "paper", "--vcs", "none"]));
    let doc = tmp.path().join("paper");
    fs::write(
        doc.join("src/paper.tex"),
        "\\documentclass{article}\n\\usepackage{macros}\n\\begin{document}\n\\macroshello\n\\end{document}\n",
    )
    .unwrap();

    let without = quire(&doc, tmp.path(), &["build"]);
    assert!(!without.status.success());
    assert!(String::from_utf8_lossy(&without.stderr).contains("macros.sty"));

    ok(&quire(&doc, tmp.path(), &["add", "macros", "--path", "../macros"]));
    ok(&quire(&doc, tmp.path(), &["build", "--profile", "draft"]));
    assert!(doc.join("target/draft/paper.pdf").is_file());
    let driver = fs::read_to_string(doc.join("target/draft/quire-driver.tex")).unwrap();
    assert!(driver.contains("\\PassOptionsToClass{draft}{article}"));
}

/// A repository of styles with one commit, and a document depending on it.
fn project_with_git_dep(tmp: &Path, home: &Path) -> (std::path::PathBuf, std::path::PathBuf) {
    style_folder(tmp);
    let pkg = tmp.join("macros");
    git(&pkg, &["init", "-q"]);
    git(&pkg, &["add", "-A"]);
    git(&pkg, &["commit", "-qm", "one"]);
    ok(&quire(tmp, home, &["new", "paper", "--vcs", "none"]));
    let doc = tmp.join("paper");
    let manifest = fs::read_to_string(doc.join("quire.toml")).unwrap();
    let manifest = manifest.replacen(
        "[dependencies]\n",
        &format!("[dependencies]\nmacros = {{ git = \"{}\" }}\n", file_url(&pkg)),
        1,
    );
    fs::write(doc.join("quire.toml"), manifest).unwrap();
    (pkg, doc)
}

#[test]
fn locked_refuses_to_change_the_lockfile() {
    if !has("git") {
        return;
    }
    let tmp = TempDir::new().unwrap();
    let home = tmp.path().join("home");
    let (_, doc) = project_with_git_dep(tmp.path(), &home);

    let out = quire(&doc, &home, &["fetch", "--locked"]);
    assert!(!out.status.success());
    assert!(String::from_utf8_lossy(&out.stderr).contains("not in quire.lock"));
    assert!(!doc.join("quire.lock").exists());

    ok(&quire(&doc, &home, &["fetch"]));
    ok(&quire(&doc, &home, &["fetch", "--locked"]));
    assert!(!quire(&doc, &home, &["update", "--locked"]).status.success());
}

#[test]
fn offline_uses_only_the_cache() {
    if !has("git") {
        return;
    }
    let tmp = TempDir::new().unwrap();
    let home = tmp.path().join("home");
    let (_, doc) = project_with_git_dep(tmp.path(), &home);

    let out = quire(&doc, &home, &["fetch", "--offline"]);
    assert!(!out.status.success());
    assert!(String::from_utf8_lossy(&out.stderr).contains("--offline"));

    ok(&quire(&doc, &home, &["fetch"]));
    // Once cached and locked, a frozen resolve needs no network.
    ok(&quire(&doc, &home, &["fetch", "--frozen"]));
}

#[test]
fn json_messages_describe_errors_and_artifacts() {
    if !has("latexmk") {
        return;
    }
    let tmp = TempDir::new().unwrap();
    ok(&quire(tmp.path(), tmp.path(), &["new", "paper", "--vcs", "none"]));
    let doc = tmp.path().join("paper");
    let main = doc.join("src/paper.tex");
    fs::write(
        &main,
        r"\documentclass{article}
\begin{document}
\nosuchmacro
\end{document}
",
    )
    .unwrap();

    let parse = |out: &Output| -> Vec<serde_json::Value> {
        String::from_utf8_lossy(&out.stdout)
            .lines()
            .map(|l| serde_json::from_str(l).unwrap_or_else(|e| panic!("not JSON: {l} ({e})")))
            .collect()
    };

    let failed = quire(&doc, tmp.path(), &["build", "--message-format", "json"]);
    assert!(!failed.status.success());
    let messages = parse(&failed);
    let error = messages.iter().find(|m| m["reason"] == "compiler-message").expect("an error message");
    assert_eq!(error["message"]["level"], "error");
    assert_eq!(error["message"]["line"], 3);
    assert!(error["message"]["file"].as_str().unwrap().ends_with("src/paper.tex"));
    assert_eq!(messages.last().unwrap()["success"], false);

    fs::write(
        &main,
        r"\documentclass{article}
\begin{document}
Hi
\end{document}
",
    )
    .unwrap();
    let built = quire(&doc, tmp.path(), &["build", "--message-format", "json"]);
    let messages = parse(&built);
    let artifact = messages.iter().find(|m| m["reason"] == "document-artifact").unwrap_or_else(|| {
        let log = fs::read(doc.join("target/dev/paper.log")).unwrap_or_default();
        let verbose = quire(&doc, tmp.path(), &["build", "-v", "--message-format", "json"]);
        let verbose_err = String::from_utf8_lossy(&verbose.stderr).to_string();
        let tail: Vec<&str> = verbose_err.lines().rev().take(80).collect::<Vec<_>>().into_iter().rev().collect();
        let main_now = fs::read_to_string(doc.join("src/paper.tex")).unwrap_or_default();
        panic!(
            "no artifact message\nmain.tex now:\n{main_now}\nverbose rerun (exit {:?}):\n{}\nstdout:\n{}\nstderr:\n{}\nlog head: {}\nlog tail:\n{}",
            verbose.status.code(),
            tail.join("\n"),
            String::from_utf8_lossy(&built.stdout),
            String::from_utf8_lossy(&built.stderr),
            String::from_utf8_lossy(&log).lines().next().unwrap_or_default(),
            String::from_utf8_lossy(&log)
                .lines()
                .rev()
                .take(40)
                .collect::<Vec<_>>()
                .into_iter()
                .rev()
                .collect::<Vec<_>>()
                .join("\n")
        )
    });
    assert!(artifact["pdf"].as_str().unwrap().ends_with("target/dev/paper.pdf"));
    assert_eq!(messages.last().unwrap()["reason"], "build-finished");
    assert_eq!(messages.last().unwrap()["success"], true);
}

/// Names and contents (as text) of the files in a zip.
fn zip_entries(path: &Path) -> std::collections::BTreeMap<String, String> {
    let mut archive = zip::ZipArchive::new(fs::File::open(path).unwrap()).unwrap();
    (0..archive.len())
        .map(|i| {
            let mut file = archive.by_index(i).unwrap();
            let mut bytes = Vec::new();
            std::io::Read::read_to_end(&mut file, &mut bytes).unwrap();
            (file.name().unwrap().to_string(), String::from_utf8_lossy(&bytes).into_owned())
        })
        .collect()
}

/// A paper with a chapter, a bibliography, comments and a path dependency.
fn arxiv_project(tmp: &Path) -> std::path::PathBuf {
    style_folder(tmp);
    ok(&quire(tmp, tmp, &["new", "paper", "--vcs", "none"]));
    let doc = tmp.join("paper");
    fs::create_dir_all(doc.join("src/chapters")).unwrap();
    fs::write(
        doc.join("src/paper.tex"),
        r"\documentclass{article}
\usepackage{macros}
\begin{document}
\macroshello
\input{chapters/intro}
\bibliographystyle{plain}
\bibliography{refs}
\end{document}
",
    )
    .unwrap();
    fs::write(
        doc.join("src/chapters/intro.tex"),
        r"% SECRET reviewer notes
Intro text, 100\% done. % TODO SECRET
See \cite{knuth}.
",
    )
    .unwrap();
    fs::write(doc.join("src/refs.bib"), "@book{knuth, author={D. Knuth}, title={The TeXbook}, year={1984}}\n").unwrap();
    ok(&quire(&doc, tmp, &["add", "macros", "--path", "../macros"]));
    doc
}

#[test]
fn pack_produces_a_self_contained_reproducible_bundle() {
    if !has("latexmk") {
        return;
    }
    let tmp = TempDir::new().unwrap();
    let doc = arxiv_project(tmp.path());
    ok(&quire(&doc, tmp.path(), &["pack", "--verify", "local"]));
    let zip_path = doc.join("target/arxiv/paper-arxiv.zip");
    let first = fs::read(&zip_path).unwrap();

    let entries = zip_entries(&zip_path);
    let names: Vec<&str> = entries.keys().map(String::as_str).collect();
    assert_eq!(names, vec!["00README.json", "chapters/intro.tex", "macros.sty", "paper.bbl", "paper.tex"]);
    assert!(entries["paper.tex"].starts_with("\\pdfoutput=1\n"));
    assert!(entries["paper.tex"].contains(r"\def\QuireProfile{release}"));
    assert!(!entries["chapters/intro.tex"].contains("SECRET"));
    assert!(entries["chapters/intro.tex"].contains(r"100\% done. %"));
    assert!(entries["paper.bbl"].contains("TeXbook"));

    ok(&quire(&doc, tmp.path(), &["pack", "--verify", "local"]));
    assert_eq!(fs::read(&zip_path).unwrap(), first, "packing twice gave different bytes");
}

#[test]
fn pack_can_flatten_inputs() {
    if !has("latexmk") {
        return;
    }
    let tmp = TempDir::new().unwrap();
    let doc = arxiv_project(tmp.path());
    let manifest = fs::read_to_string(doc.join("quire.toml")).unwrap();
    fs::write(doc.join("quire.toml"), format!("{manifest}\n[target.arxiv]\nflatten = true\n")).unwrap();
    ok(&quire(&doc, tmp.path(), &["pack", "--verify", "local"]));
    let entries = zip_entries(&doc.join("target/arxiv/paper-arxiv.zip"));
    assert!(!entries.contains_key("chapters/intro.tex"));
    assert!(entries["paper.tex"].contains("Intro text"));
    assert!(!entries["paper.tex"].contains(r"\input{chapters/intro}"));
}

#[test]
fn pack_rejects_files_arxiv_would_not_have() {
    if !has("latexmk") {
        return;
    }
    let tmp = TempDir::new().unwrap();
    let doc = arxiv_project(tmp.path());
    // A file outside both the project and its dependencies: the local build
    // finds it, arXiv would not.
    let outside = tmp.path().join("outside.tex");
    fs::write(&outside, "Outside text.\n").unwrap();
    let main = fs::read_to_string(doc.join("src/paper.tex")).unwrap();
    let outside_path = outside.to_string_lossy().replace('\\', "/");
    fs::write(
        doc.join("src/paper.tex"),
        main.replace(r"\macroshello", &format!(r"\macroshello\input{{{outside_path}}}")),
    )
    .unwrap();
    ok(&quire(&doc, tmp.path(), &["build"]));
    let out = quire(&doc, tmp.path(), &["pack", "--verify", "local"]);
    assert!(!out.status.success());
    assert!(String::from_utf8_lossy(&out.stderr).contains("outside.tex"), "{}", String::from_utf8_lossy(&out.stderr));
}

#[test]
fn pack_refuses_shell_escape() {
    let tmp = TempDir::new().unwrap();
    ok(&quire(tmp.path(), tmp.path(), &["new", "paper", "--vcs", "none"]));
    let doc = tmp.path().join("paper");
    let manifest = fs::read_to_string(doc.join("quire.toml")).unwrap();
    fs::write(doc.join("quire.toml"), format!("{manifest}\n[build]\nshell-escape = true\n")).unwrap();
    let out = quire(&doc, tmp.path(), &["pack", "--verify", "local"]);
    assert!(!out.status.success());
    assert!(String::from_utf8_lossy(&out.stderr).contains("shell-escape"));
}

/// A 1x1 PNG.
const PNG: &[u8] = &[
    137, 80, 78, 71, 13, 10, 26, 10, 0, 0, 0, 13, 73, 72, 68, 82, 0, 0, 0, 1, 0, 0, 0, 1, 8, 4, 0, 0, 0, 181, 28, 12,
    2, 0, 0, 0, 11, 73, 68, 65, 84, 120, 218, 99, 100, 96, 0, 0, 0, 6, 0, 2, 48, 129, 208, 47, 0, 0, 0, 0, 73, 69, 78,
    68, 174, 66, 96, 130,
];

/// An arXiv-style paper whose main file is in a subfolder while its paths are
/// relative to the top folder, where arXiv compiles.
fn subfolder_project(tmp: &Path) -> std::path::PathBuf {
    let doc = tmp.join("paper");
    for dir in ["EJ/sections", "figs", "bib"] {
        fs::create_dir_all(doc.join(dir)).unwrap();
    }
    fs::write(doc.join("quire.toml"), "[document]\nname = \"paper\"\nmain = \"EJ/paper.tex\"\nroot = \".\"\n").unwrap();
    fs::write(
        doc.join("EJ/paper.tex"),
        r"\documentclass{article}
\usepackage{graphicx}
\begin{document}
\input{EJ/sections/intro}
\includegraphics{figs/dot}
\bibliographystyle{plain}
\bibliography{bib/refs}
\end{document}
",
    )
    .unwrap();
    fs::write(doc.join("EJ/sections/intro.tex"), "Intro text, see \\cite{knuth}.\n").unwrap();
    fs::write(doc.join("figs/dot.png"), PNG).unwrap();
    fs::write(doc.join("bib/refs.bib"), "@book{knuth, author={D. Knuth}, title={The TeXbook}, year={1984}}\n").unwrap();
    doc
}

#[test]
fn builds_and_packs_a_main_file_in_a_subfolder() {
    if !has("latexmk") {
        return;
    }
    let tmp = TempDir::new().unwrap();
    let doc = subfolder_project(tmp.path());
    let out = ok(&quire(&doc, tmp.path(), &["build"]));
    assert!(!out.contains("undefined citations"), "{out}");
    assert!(doc.join("target/dev/paper.pdf").is_file());

    // Packing builds the release profile, then compiles the bundle on its own
    // from its top folder, as arXiv does.
    ok(&quire(&doc, tmp.path(), &["pack", "--verify", "local"]));
    let entries = zip_entries(&doc.join("target/arxiv/paper-arxiv.zip"));
    let names: Vec<&str> = entries.keys().map(String::as_str).collect();
    assert_eq!(names, vec!["00README.json", "EJ/paper.tex", "EJ/sections/intro.tex", "figs/dot.png", "paper.bbl"]);
    let readme: serde_json::Value = serde_json::from_str(&entries["00README.json"]).unwrap();
    assert_eq!(readme["sources"][0]["filename"], "EJ/paper.tex");
    assert_eq!(readme["sources"][0]["usage"], "toplevel");
    assert!(entries["paper.bbl"].contains("TeXbook"));

    // Without `root`, TeX runs in `EJ/` and cannot find the files.
    fs::write(doc.join("quire.toml"), "[document]\nname = \"paper\"\nmain = \"EJ/paper.tex\"\n").unwrap();
    assert!(!quire(&doc, tmp.path(), &["build"]).status.success());
}

#[test]
fn init_compiles_from_the_top_folder_when_the_arxiv_readme_says_so() {
    let tmp = TempDir::new().unwrap();
    let doc = subfolder_project(tmp.path());
    fs::remove_file(doc.join("quire.toml")).unwrap();
    fs::write(doc.join("00README.json"), r#"{"sources":[{"filename":"EJ/paper.tex","usage":"toplevel"}]}"#).unwrap();
    ok(&quire(&doc, tmp.path(), &["init", "--vcs", "none"]));
    let manifest = fs::read_to_string(doc.join("quire.toml")).unwrap();
    assert!(manifest.contains("main = \"EJ/paper.tex\""), "{manifest}");
    assert!(manifest.contains("root = \".\""), "{manifest}");
}

/// A new document for `engine` builds, and its arXiv bundle compiles on its own
/// and names the engine in 00README.json.
fn builds_and_packs_with(engine: &str) {
    if !has_tex_tool(engine) {
        return;
    }
    let tmp = TempDir::new().unwrap();
    ok(&quire(tmp.path(), tmp.path(), &["new", "paper", "--engine", engine, "--vcs", "none"]));
    let doc = tmp.path().join("paper");
    let main = fs::read_to_string(doc.join("src/paper.tex")).unwrap();
    assert!(main.contains("fontspec"), "the {engine} template should load fontspec");

    let built = quire(&doc, tmp.path(), &["build", "--message-format", "json"]);
    let text = ok(&built);
    assert!(doc.join("target/dev/paper.pdf").is_file(), "{text}");
    assert!(!doc.join("target/dev/preamble").exists(), "the preamble cache is for pdflatex only");

    // arXiv has no lualatex, so packing refuses it.
    if engine == "lualatex" {
        let out = quire(&doc, tmp.path(), &["pack", "--verify", "local"]);
        assert!(!out.status.success());
        assert!(String::from_utf8_lossy(&out.stderr).contains("arXiv does not compile with lualatex"));
        return;
    }
    ok(&quire(&doc, tmp.path(), &["pack", "--verify", "local"]));
    let entries = zip_entries(&doc.join("target/arxiv/paper-arxiv.zip"));
    let readme: serde_json::Value = serde_json::from_str(&entries["00README.json"]).unwrap();
    assert_eq!(readme["process"]["compiler"], engine);
    assert_eq!(readme["texlive_version"], 2025);
    assert_eq!(readme["sources"][0]["filename"], "paper.tex");
    assert!(!entries["paper.tex"].starts_with("\\pdfoutput"), "\\pdfoutput is for pdflatex only");
}

#[test]
fn builds_and_packs_with_xelatex() {
    builds_and_packs_with("xelatex");
}

#[test]
fn builds_and_packs_with_lualatex() {
    builds_and_packs_with("lualatex");
}

#[test]
fn builds_and_packs_a_biblatex_bibliography_with_biber() {
    if !has_tex_tool("biber") {
        return;
    }
    let tmp = TempDir::new().unwrap();
    ok(&quire(tmp.path(), tmp.path(), &["new", "paper", "--vcs", "none"]));
    let doc = tmp.path().join("paper");
    fs::write(
        doc.join("src/paper.tex"),
        r"\documentclass{article}
\usepackage[backend=biber]{biblatex}
\addbibresource{refs.bib}
\begin{document}
As shown by \textcite{knuth}.
\printbibliography
\end{document}
",
    )
    .unwrap();
    fs::write(doc.join("src/refs.bib"), "@book{knuth, author={Donald Knuth}, title={The TeXbook}, year={1984}}\n")
        .unwrap();

    // latexmk runs Biber and reruns TeX until the citation resolves.
    let built = ok(&quire(&doc, tmp.path(), &["build"]));
    assert!(!built.contains("undefined citations"), "{built}");
    let bbl = fs::read_to_string(doc.join("target/dev/paper.bbl")).unwrap();
    assert!(bbl.contains("TeXbook"), "{bbl}");

    // arXiv uses the shipped .bbl as it is, so its biblatex format must be the
    // one arXiv's TeX Live reads: 3.3 for 2025, 3.2 for 2023. Pack for the
    // year this biblatex matches, then check the other year is refused.
    let (matching, other) = if bbl.contains("bbl format version 3.2") { (2023, 2025) } else { (2025, 2023) };
    let manifest = fs::read_to_string(doc.join("quire.toml")).unwrap();
    fs::write(doc.join("quire.toml"), format!("{manifest}\n[target.arxiv]\ntexlive = {matching}\n")).unwrap();
    ok(&quire(&doc, tmp.path(), &["pack", "--no-verify"]));
    let entries = zip_entries(&doc.join("target/arxiv/paper-arxiv.zip"));
    assert!(entries["paper.bbl"].contains("TeXbook"));

    fs::write(doc.join("quire.toml"), format!("{manifest}\n[target.arxiv]\ntexlive = {other}\n")).unwrap();
    let out = quire(&doc, tmp.path(), &["pack", "--no-verify"]);
    assert!(!out.status.success());
    assert!(String::from_utf8_lossy(&out.stderr).contains(&format!("arXiv's TeX Live {other} reads format")));
}

/// Packs the example paper and verifies it in arXiv's TeX Live image. Pulls a
/// 2.5 GB image, so it only runs when `QUIRE_TEST_ARXIV_CONTAINER` is set.
#[test]
fn verifies_in_arxivs_texlive() {
    if std::env::var("QUIRE_TEST_ARXIV_CONTAINER").unwrap_or_default().is_empty() {
        eprintln!("skipping: set QUIRE_TEST_ARXIV_CONTAINER=1 to verify in arXiv's TeX Live image");
        return;
    }
    assert!(has("latexmk"), "the arXiv container test needs latexmk to build the paper first");
    let tmp = TempDir::new().unwrap();
    let doc = arxiv_project(tmp.path());
    let packed = ok(&quire(&doc, tmp.path(), &["pack", "--verify", "arxiv"]));
    assert!(packed.contains("compiles with arXiv's TeX Live 2025"), "{packed}");
    let entries = zip_entries(&doc.join("target/arxiv/paper-arxiv.zip"));
    let readme: serde_json::Value = serde_json::from_str(&entries["00README.json"]).unwrap();
    assert_eq!(readme["texlive_version"], 2025);

    // A style file only this computer has, in the personal TeX folder, is not
    // packed, so arXiv's TeX Live can't find it.
    let texmf = tmp.path().join("texmf");
    fs::create_dir_all(texmf.join("tex/latex/onlyhere")).unwrap();
    fs::write(
        texmf.join("tex/latex/onlyhere/onlyhere.sty"),
        "\\ProvidesPackage{onlyhere}\n\\newcommand\\onlyhere{Here.}\n",
    )
    .unwrap();
    let main = fs::read_to_string(doc.join("src/paper.tex")).unwrap();
    let main = main.replace("\\begin{document}", "\\usepackage{onlyhere}\n\\begin{document}\n\\onlyhere");
    fs::write(doc.join("src/paper.tex"), main).unwrap();
    let pack = |verify: &str| {
        Command::new(env!("CARGO_BIN_EXE_quire"))
            .current_dir(&doc)
            .env("QUIRE_HOME", tmp.path())
            .env("TEXMFHOME", &texmf)
            .args(["pack", "--verify", verify])
            .output()
            .unwrap()
    };
    let arxiv = pack("arxiv");
    let stderr = String::from_utf8_lossy(&arxiv.stderr);
    assert!(!arxiv.status.success(), "the arXiv check passed without onlyhere.sty:\n{stderr}");
    assert!(stderr.contains("onlyhere.sty"), "{stderr}");
}

/// Runs `quire watch` in `dir` with its output in `log`, and stops it when dropped.
struct Watch {
    child: std::process::Child,
    log: std::path::PathBuf,
}

impl Watch {
    fn start(dir: &Path, home: &Path) -> Watch {
        let log = home.join("watch.log");
        let child = Command::new(env!("CARGO_BIN_EXE_quire"))
            .current_dir(dir)
            .env("QUIRE_HOME", home)
            .arg("watch")
            .stdout(std::process::Stdio::null())
            .stderr(fs::File::create(&log).unwrap())
            .spawn()
            .expect("run quire watch");
        Watch { child, log }
    }

    fn output(&self) -> String {
        fs::read_to_string(&self.log).unwrap_or_default()
    }

    /// How many builds have finished, counting failed ones.
    fn builds(&self) -> usize {
        self.output().matches("Watching").count()
    }

    /// Wait until `n` builds have finished.
    fn wait_for_builds(&self, n: usize) {
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(180);
        while self.builds() < n {
            assert!(std::time::Instant::now() < deadline, "waited for build {n}; output so far:\n{}", self.output());
            std::thread::sleep(std::time::Duration::from_millis(200));
        }
    }
}

impl Drop for Watch {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

#[test]
fn watch_rebuilds_on_changes_and_only_then() {
    if !has("latexmk") {
        return;
    }
    let tmp = TempDir::new().unwrap();
    ok(&quire(tmp.path(), tmp.path(), &["new", "paper", "--vcs", "none"]));
    let doc = tmp.path().join("paper");
    let main = doc.join("src/paper.tex");
    let pdf = doc.join("target/dev/paper.pdf");

    let mut watch = Watch::start(&doc, tmp.path());
    watch.wait_for_builds(1);
    assert!(pdf.is_file(), "{}", watch.output());
    let first = fs::metadata(&pdf).unwrap().modified().unwrap();

    // The files a build writes, in target/ and next to the sources, must not
    // start another build.
    std::thread::sleep(std::time::Duration::from_secs(3));
    assert_eq!(watch.builds(), 1, "rebuilt without a change:\n{}", watch.output());

    // Neither do changes to build output or the lockfile.
    fs::write(doc.join("target/dev/scratch.txt"), "x").unwrap();
    fs::write(doc.join("quire.lock"), "version = 1\n").unwrap();
    std::thread::sleep(std::time::Duration::from_secs(2));
    assert_eq!(watch.builds(), 1, "rebuilt for an ignored file:\n{}", watch.output());

    // Editing the document rebuilds it, once.
    let source = fs::read_to_string(&main).unwrap();
    fs::write(&main, source.replace("\\section{Introduction}", "\\section{Changed}")).unwrap();
    watch.wait_for_builds(2);
    assert!(watch.output().contains("Changed"), "{}", watch.output());
    assert!(fs::metadata(&pdf).unwrap().modified().unwrap() > first, "PDF not rewritten:\n{}", watch.output());
    std::thread::sleep(std::time::Duration::from_secs(3));
    assert_eq!(watch.builds(), 2, "rebuilt more than once for one change:\n{}", watch.output());

    // A broken document reports its error and keeps watching.
    fs::write(&main, source.replace("\\section{Introduction}", "\\nosuchmacro")).unwrap();
    watch.wait_for_builds(3);
    assert!(watch.output().contains("Undefined control sequence"), "{}", watch.output());
    assert!(watch.child.try_wait().unwrap().is_none(), "watch stopped after a failed build");
}
