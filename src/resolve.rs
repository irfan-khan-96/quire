//! Dependency resolution: finds the folder of each path and git dependency
//! and maintains `quire.lock`. Only the dependencies in the project's own
//! `quire.toml` count: a dependency's `quire.toml`, if it has one, is not used.

use std::collections::BTreeMap;
use std::env;
use std::ffi::OsString;
use std::fs;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail};

use crate::filelock::{self, FileLock};
use crate::git;
use crate::lock::{LockedPackage, Lockfile};
use crate::manifest::{DepSpec, MANIFEST_NAME, RawDependency};
use crate::project::{Project, normalize, quire_home, tex_path};
use crate::shell;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Source {
    Path,
    Git { url: String, rev: String },
}

#[derive(Debug, Clone)]
pub struct ResolvedDep {
    pub name: String,
    pub source: Source,
    /// The dependency's folder, which TeX searches recursively.
    pub root: PathBuf,
}

pub struct Resolution {
    pub deps: Vec<ResolvedDep>,
}

pub enum Update {
    None,
    All,
    Only(Vec<String>),
}

impl Update {
    fn includes(&self, name: &str) -> bool {
        match self {
            Update::None => false,
            Update::All => true,
            Update::Only(names) => names.iter().any(|n| n == name),
        }
    }
}

/// Network and lockfile policy, from `--locked`, `--offline` and `--frozen`.
#[derive(Debug, Clone, Copy, Default)]
pub struct Policy {
    /// Fail instead of changing `quire.lock`.
    pub locked: bool,
    /// Never touch the network; use only the local cache.
    pub offline: bool,
}

pub fn resolve(project: &Project, update: &Update, policy: Policy) -> Result<Resolution> {
    if policy.locked && !matches!(update, Update::None) {
        bail!("cannot update dependencies with --locked or --frozen");
    }
    let lock_path = project.lock_path();
    let old_lock = Lockfile::load(&lock_path)?;
    let mut new_lock = Lockfile::default();

    let mut deps = Vec::new();
    let mut home: Option<PathBuf> = None;
    // Held while the shared git cache is in use.
    let mut cache_lock: Option<FileLock> = None;

    for (name, raw) in &project.manifest.dependencies {
        let (source, root) = match raw.to_spec(name)? {
            DepSpec::Path { path } => {
                let root = normalize(&project.root.join(&path)).with_context(|| format!("path dependency `{name}`"))?;
                (Source::Path, root)
            }
            DepSpec::Git { url, reference } => {
                if home.is_none() {
                    home = Some(quire_home()?);
                }
                let home = home.as_deref().unwrap();
                if cache_lock.is_none() {
                    cache_lock = Some(filelock::acquire(&home.join(".package-cache"), "package cache")?);
                }
                let source = format!("git+{url}{}", reference.query());
                let locked = match update.includes(name) {
                    true => None,
                    false => old_lock.find(name, &source).map(|p| p.rev.clone()),
                };
                // The revision names a cache folder and is passed to git, so it
                // must be a plain commit hash.
                if let Some(rev) = &locked
                    && !is_commit_hash(rev)
                {
                    bail!(
                        "quire.lock gives `{name}` the revision `{rev}`, which is not a commit hash\n\
                         help: run `quire update {name}` to pick a new revision"
                    );
                }
                if locked.is_none() && policy.locked {
                    bail!(
                        "`{name}` ({source}) is not in quire.lock, and --locked was given\n\
                         help: run `quire fetch` without --locked and commit quire.lock"
                    );
                }
                let db = git::ensure_db(home, name, &url, policy.offline)?;
                let rev = match locked {
                    Some(rev) => {
                        if !git::has_commit(&db.path, &rev) {
                            if policy.offline {
                                bail!("revision {rev} of `{name}` is not in the local cache, and --offline was given");
                            }
                            git::fetch(&db.path, &url)?;
                            if !git::has_commit(&db.path, &rev) {
                                bail!(
                                    "locked revision {rev} of `{name}` no longer exists in `{url}`\n\
                                     help: run `quire update {name}` to pick a new revision"
                                );
                            }
                        }
                        rev
                    }
                    None => {
                        if policy.offline {
                            shell::warn(format!("using cached `{name}` without fetching (--offline)"));
                        } else if !db.fresh {
                            git::fetch(&db.path, &url)?;
                        }
                        git::resolve_ref(&db.path, &reference, &url)
                            .with_context(|| format!("git dependency `{name}`"))?
                    }
                };
                let root = normalize(&git::checkout(home, name, &url, &db.path, &rev)?)?;
                new_lock.packages.push(LockedPackage { name: name.clone(), source, rev: rev.clone() });
                (Source::Git { url, rev }, root)
            }
        };

        let missing = unlisted_dependencies(&root, &project.manifest.dependencies);
        if !missing.is_empty() {
            shell::warn(format!(
                "`{name}` lists dependencies of its own that quire does not follow; add them to your quire.toml: {}",
                missing.join(", ")
            ));
        }
        deps.push(ResolvedDep { name: name.clone(), source, root });
    }

    let current = fs::read_to_string(&lock_path).ok();
    let wanted = new_lock.render();
    let needs_write =
        (!new_lock.packages.is_empty() || current.is_some()) && current.as_deref() != Some(wanted.as_str());
    if needs_write {
        if policy.locked {
            bail!(
                "quire.lock needs to be updated, but --locked was given\n\
                 help: run `quire fetch` without --locked and commit quire.lock"
            );
        }
        fs::write(&lock_path, wanted).with_context(|| format!("failed to write `{}`", lock_path.display()))?;
    }
    drop(cache_lock);
    Ok(Resolution { deps })
}

/// Path and git dependencies that the `quire.toml` of the dependency in `root`
/// asks for (older versions followed them) and the project does not list.
fn unlisted_dependencies(root: &Path, listed: &BTreeMap<String, RawDependency>) -> Vec<String> {
    let Ok(text) = fs::read_to_string(root.join(MANIFEST_NAME)) else { return Vec::new() };
    let Ok(manifest) = toml::from_str::<toml::Table>(&text) else { return Vec::new() };
    let Some(theirs) = manifest.get("dependencies").and_then(|d| d.as_table()) else { return Vec::new() };
    theirs
        .iter()
        .filter(|(name, dep)| (dep.get("path").is_some() || dep.get("git").is_some()) && !listed.contains_key(*name))
        .map(|(name, _)| format!("`{name}`"))
        .collect()
}

/// A full SHA-1 or SHA-256 commit hash.
fn is_commit_hash(rev: &str) -> bool {
    matches!(rev.len(), 40 | 64) && rev.bytes().all(|b| b.is_ascii_hexdigit())
}

impl Resolution {
    /// Directories TeX should search, in priority order.
    pub fn search_dirs(&self) -> Vec<PathBuf> {
        self.deps.iter().map(|d| d.root.clone()).collect()
    }

    /// Environment variables pointing TeX, BibTeX and Biber at the dependencies.
    ///
    /// BibTeX and Biber run in the output directory, so `.` is not the folder
    /// TeX runs in (`tex_dir`): it is added explicitly so `.bib`/`.bst` files
    /// next to the document are found.
    pub fn search_env(&self, tex_dir: &Path) -> Vec<(&'static str, OsString)> {
        let dirs = self.search_dirs();
        let mut bib_dirs = vec![tex_dir.to_path_buf()];
        bib_dirs.extend(dirs.iter().cloned());
        let mut env_vars = Vec::new();
        for (var, dirs) in [("TEXINPUTS", &dirs), ("BIBINPUTS", &bib_dirs), ("BSTINPUTS", &bib_dirs)] {
            if dirs.is_empty() {
                continue;
            }
            let existing = env::var(var).ok();
            env_vars.push((var, OsString::from(search_path_value(dirs, existing.as_deref()))));
        }
        env_vars
    }
}

/// Build a kpathsea search path: `.`, each directory searched recursively
/// (`dir//`), then the user's existing value or (via the trailing separator)
/// the distribution's default path.
pub fn search_path_value(dirs: &[PathBuf], existing: Option<&str>) -> String {
    let sep = if cfg!(windows) { ";" } else { ":" };
    let mut parts = vec![".".to_string()];
    parts.extend(dirs.iter().map(|d| format!("{}//", tex_path(d).trim_end_matches('/'))));
    let ours = parts.join(sep);
    match existing {
        Some(existing) if !existing.is_empty() => format!("{ours}{sep}{existing}"),
        _ => format!("{ours}{sep}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_commit_hashes_are_revisions() {
        assert!(is_commit_hash(&"a1".repeat(20)));
        assert!(is_commit_hash(&"0".repeat(64)));
        assert!(!is_commit_hash("main"));
        assert!(!is_commit_hash(&format!("../{}", "a".repeat(37))));
    }

    #[test]
    fn finds_dependencies_of_dependencies_that_are_not_listed() {
        let dir = tempfile::tempdir().unwrap();
        let listed = BTreeMap::from([("base".to_string(), RawDependency::Version("*".into()))]);
        assert!(unlisted_dependencies(dir.path(), &listed).is_empty());
        fs::write(
            dir.path().join(MANIFEST_NAME),
            "[package]\nname = \"x\"\n[dependencies]\nsiunitx = \"*\"\nbase = { path = \"b\" }\nother = { git = \"g\" }\n",
        )
        .unwrap();
        assert_eq!(unlisted_dependencies(dir.path(), &listed), ["`other`"]);
    }

    #[test]
    fn search_path_appends_default() {
        let sep = if cfg!(windows) { ";" } else { ":" };
        let dirs = vec![PathBuf::from("/a/b"), PathBuf::from("/c/")];
        assert_eq!(search_path_value(&dirs, None), format!(".{sep}/a/b//{sep}/c//{sep}"));
        assert_eq!(search_path_value(&dirs, Some("/x")), format!(".{sep}/a/b//{sep}/c//{sep}/x"));
    }
}
