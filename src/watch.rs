//! `quire watch`: rebuild when the project or a path dependency changes.

use std::collections::BTreeSet;
use std::fs;
use std::path::{Component, Path, PathBuf};
use std::sync::mpsc;
use std::time::{Duration, SystemTime};

use anyhow::{Context, Result};
use notify_debouncer_mini::{new_debouncer, notify::RecursiveMode};

use crate::compile::{self, BuildRequest};
use crate::lock::LOCK_NAME;
use crate::pack::parse_fls_outputs;
use crate::project::{Project, tex_path};
use crate::resolve::{self, Policy, Source, Update};
use crate::shell;

/// Folders that packages fill from outside TeX (so the recorder does not list
/// them) during a build: minted's cache and svg's converted figures.
const GENERATED_DIR_PREFIXES: [&str; 2] = ["_minted", "svg-inkscape"];

pub fn watch(root: &Path, req: &BuildRequest, policy: Policy) -> Result<()> {
    let (tx, rx) = mpsc::channel();
    let mut debouncer = new_debouncer(Duration::from_millis(300), tx).context("failed to start the file watcher")?;
    let mut watched: BTreeSet<PathBuf> = BTreeSet::new();
    // Files the last build wrote outside `target` (some packages write next to
    // the sources); changes to them must not start another build.
    let mut written: BTreeSet<String> = BTreeSet::new();

    // Returns when the build started.
    let mut cycle = |watched: &mut BTreeSet<PathBuf>, written: &mut BTreeSet<String>| {
        let started = SystemTime::now();
        let (dirs, outputs) = build_once(root, req, policy);
        written.extend(outputs.iter().map(|p| key(p)));
        for dir in dirs {
            if watched.contains(&dir) {
                continue;
            }
            match debouncer.watcher().watch(&dir, RecursiveMode::Recursive) {
                Ok(()) => {
                    watched.insert(dir);
                }
                Err(e) => shell::warn(format!("cannot watch `{}`: {e}", dir.display())),
            }
        }
        shell::status("Watching", "for changes (press Ctrl-C to stop)");
        started
    };

    let mut last_build = cycle(&mut watched, &mut written);
    for result in rx {
        match result {
            Ok(events) => {
                let changed =
                    events.iter().find(|e| is_relevant(&e.path, &written) && modified_since(&e.path, last_build));
                if let Some(event) = changed {
                    shell::status("Changed", event.path.display());
                    last_build = cycle(&mut watched, &mut written);
                }
            }
            Err(e) => shell::warn(format!("watch error: {e}")),
        }
    }
    Ok(())
}

/// Build once, printing any error. Returns the directories to watch (the
/// project plus its path dependencies) and the files the build wrote.
fn build_once(root: &Path, req: &BuildRequest, policy: Policy) -> (Vec<PathBuf>, Vec<PathBuf>) {
    let mut dirs = vec![root.to_path_buf()];
    let mut outputs = Vec::new();
    let result = (|| -> Result<()> {
        let project = Project::load(root)?;
        let resolution = resolve::resolve(&project, &Update::None, policy)?;
        dirs.extend(resolution.deps.iter().filter(|d| d.source == Source::Path).filter_map(|d| d.root.clone()));
        let built = compile::build(&project, &resolution, req);
        // A failed build still wrote files; its recorder lists them.
        if let Some(doc) = &project.manifest.document {
            let fls = project.target_dir().join(&req.profile).join(format!("{}.fls", doc.name));
            if let Ok(text) = fs::read_to_string(fls) {
                outputs.extend(parse_fls_outputs(&text));
            }
        }
        built.map(|_| ())
    })();
    req.reporter.finished(result.is_ok());
    if let Err(e) = result {
        shell::error(&e);
    }
    (dirs, outputs)
}

/// Whether `path` was modified (or removed) at or after `since`.
///
/// Some watchers also report files that were only opened or read: on Linux,
/// every build reading `quire.toml` and the sources would start the next
/// build. Reading a file leaves its modification time alone, so this tells
/// real changes from reads.
fn modified_since(path: &Path, since: SystemTime) -> bool {
    match fs::metadata(path).and_then(|m| m.modified()) {
        Ok(modified) => modified >= since,
        // Gone, or unreadable: treat it as changed.
        Err(_) => true,
    }
}

/// A path in a form that compares equal however TeX and the watcher spell it.
fn key(path: &Path) -> String {
    let text = tex_path(path).replace("/./", "/");
    if cfg!(windows) { text.to_lowercase() } else { text }
}

/// Ignore build output, files the build wrote, VCS internals and the lockfile
/// quire itself writes.
fn is_relevant(path: &Path, written: &BTreeSet<String>) -> bool {
    if path.file_name().is_some_and(|n| n == LOCK_NAME) || written.contains(&key(path)) {
        return false;
    }
    !path.components().any(|c| match c {
        Component::Normal(n) => {
            let n = n.to_string_lossy();
            n == "target" || n == ".git" || GENERATED_DIR_PREFIXES.iter().any(|p| n.starts_with(p))
        }
        _ => false,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_modifications_count_as_changes() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("paper.tex");
        fs::write(&file, "a").unwrap();
        std::thread::sleep(Duration::from_millis(20));
        let build = SystemTime::now();
        // Reading the file, as a build does, is not a change.
        fs::read_to_string(&file).unwrap();
        assert!(!modified_since(&file, build));
        std::thread::sleep(Duration::from_millis(20));
        fs::write(&file, "b").unwrap();
        assert!(modified_since(&file, build));
        fs::remove_file(&file).unwrap();
        assert!(modified_since(&file, build));
    }

    #[test]
    fn ignores_what_the_build_wrote() {
        let written: BTreeSet<String> = [key(Path::new("/p/src/./paper.pytxcode"))].into_iter().collect();
        assert!(!is_relevant(Path::new("/p/src/paper.pytxcode"), &written));
        assert!(!is_relevant(Path::new("/p/src/_minted-paper/x.pygtex"), &written));
        assert!(!is_relevant(Path::new("/p/target/dev/paper.log"), &written));
        assert!(!is_relevant(Path::new("/p/quire.lock"), &written));
        assert!(is_relevant(Path::new("/p/src/main.tex"), &written));
    }
}
