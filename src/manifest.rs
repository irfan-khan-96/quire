//! `quire.toml`: parsing, validation and profile resolution.

use std::collections::BTreeMap;
use std::fmt;
use std::fs;
use std::path::{Component, Path, PathBuf};

use anyhow::{Context, Result, bail};
use serde::Deserialize;

pub const MANIFEST_NAME: &str = "quire.toml";

#[derive(Debug, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub struct Manifest {
    pub document: Document,
    #[serde(default)]
    pub dependencies: BTreeMap<String, RawDependency>,
    #[serde(default)]
    pub build: BuildConfig,
    #[serde(default)]
    pub profile: BTreeMap<String, ProfileConfig>,
    /// Packaging targets, e.g. `[target.arxiv]`.
    #[serde(default)]
    pub target: BTreeMap<String, TargetConfig>,
    /// Top-level keys quire does not understand; reported as warnings.
    #[serde(flatten)]
    pub unused: BTreeMap<String, toml::Value>,
    /// Settings older versions accepted that never had an effect. They are
    /// ignored; each entry is the warning to show.
    #[serde(skip)]
    pub ignored: Vec<String>,
}

/// The document to build.
#[derive(Debug, Deserialize)]
#[serde(rename_all = "kebab-case", deny_unknown_fields)]
pub struct Document {
    pub name: String,
    #[serde(default = "default_main")]
    pub main: PathBuf,
    /// The folder TeX runs in, relative to `quire.toml`. Paths in the document
    /// (`\input`, `\includegraphics`, `\bibliography`) are relative to it.
    /// Default: the main file's folder.
    pub root: Option<PathBuf>,
    #[serde(default)]
    pub engine: Engine,
    /// Accepted before 0.2 but never used; see `Manifest::ignored`.
    texlive: Option<toml::Value>,
}

fn default_main() -> PathBuf {
    PathBuf::from("src/main.tex")
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Deserialize, clap::ValueEnum)]
#[serde(rename_all = "lowercase")]
pub enum Engine {
    #[default]
    Pdflatex,
    Xelatex,
    Lualatex,
}

impl Engine {
    pub fn as_str(self) -> &'static str {
        match self {
            Engine::Pdflatex => "pdflatex",
            Engine::Xelatex => "xelatex",
            Engine::Lualatex => "lualatex",
        }
    }

    pub fn latexmk_flag(self) -> &'static str {
        match self {
            Engine::Pdflatex => "-pdf",
            Engine::Xelatex => "-pdfxe",
            Engine::Lualatex => "-pdflua",
        }
    }
}

impl fmt::Display for Engine {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// A dependency as written in `quire.toml`, before validation.
#[derive(Debug, Clone, Deserialize)]
#[serde(untagged)]
pub enum RawDependency {
    /// `siunitx = "*"`: a package of the TeX distribution, which needs no
    /// entry. Accepted before 0.2; `Manifest::parse` drops it with a warning.
    Version(#[allow(dead_code)] String),
    Detailed(DetailedDependency),
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub struct DetailedDependency {
    pub version: Option<String>,
    pub path: Option<String>,
    pub git: Option<String>,
    pub tag: Option<String>,
    pub branch: Option<String>,
    pub rev: Option<String>,
    #[serde(flatten)]
    pub extra: BTreeMap<String, toml::Value>,
}

/// A validated dependency.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DepSpec {
    Path { path: PathBuf },
    Git { url: String, reference: GitRef },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum GitRef {
    DefaultBranch,
    Branch(String),
    Tag(String),
    Rev(String),
}

impl GitRef {
    /// Suffix used in lockfile source ids, e.g. `?tag=v1.0`.
    pub fn query(&self) -> String {
        match self {
            GitRef::DefaultBranch => String::new(),
            GitRef::Branch(b) => format!("?branch={b}"),
            GitRef::Tag(t) => format!("?tag={t}"),
            GitRef::Rev(r) => format!("?rev={r}"),
        }
    }
}

impl fmt::Display for GitRef {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            GitRef::DefaultBranch => f.write_str("the default branch"),
            GitRef::Branch(b) => write!(f, "branch `{b}`"),
            GitRef::Tag(t) => write!(f, "tag `{t}`"),
            GitRef::Rev(r) => write!(f, "revision `{r}`"),
        }
    }
}

impl RawDependency {
    /// Whether this only names a package of the TeX distribution.
    fn is_distribution_package(&self) -> bool {
        match self {
            RawDependency::Version(_) => true,
            RawDependency::Detailed(d) => d.version.is_some() && d.path.is_none() && d.git.is_none(),
        }
    }

    pub fn to_spec(&self, name: &str) -> Result<DepSpec> {
        let d = match self {
            RawDependency::Version(_) => bail!("dependency `{name}` needs a `path` or a `git` URL"),
            RawDependency::Detailed(d) => d,
        };
        if let Some(key) = d.extra.keys().next() {
            bail!(
                "dependency `{name}` has unknown key `{key}` \
                 (expected one of: path, git, tag, branch, rev)"
            );
        }
        let refs = [&d.tag, &d.branch, &d.rev].iter().filter(|r| r.is_some()).count();
        match (&d.path, &d.git) {
            (Some(_), Some(_)) => bail!("dependency `{name}` specifies both `path` and `git`; pick one"),
            (Some(path), None) => {
                if refs > 0 {
                    bail!("dependency `{name}`: `tag`, `branch` and `rev` only apply to git dependencies");
                }
                Ok(DepSpec::Path { path: PathBuf::from(path) })
            }
            (None, Some(url)) => {
                // git would read a value that starts with `-` as an option
                // (`--upload-pack=...` runs a command).
                let values = [
                    ("git", Some(url)),
                    ("tag", d.tag.as_ref()),
                    ("branch", d.branch.as_ref()),
                    ("rev", d.rev.as_ref()),
                ];
                for (key, value) in values {
                    if value.is_some_and(|v| v.trim().is_empty() || v.trim_start().starts_with('-')) {
                        bail!("dependency `{name}`: `{key}` cannot be empty or start with `-`");
                    }
                }
                if refs > 1 {
                    bail!("dependency `{name}`: specify at most one of `tag`, `branch` and `rev`");
                }
                let reference = if let Some(t) = &d.tag {
                    GitRef::Tag(t.clone())
                } else if let Some(b) = &d.branch {
                    GitRef::Branch(b.clone())
                } else if let Some(r) = &d.rev {
                    GitRef::Rev(r.clone())
                } else {
                    GitRef::DefaultBranch
                };
                Ok(DepSpec::Git { url: url.clone(), reference })
            }
            (None, None) => {
                if refs > 0 {
                    bail!("dependency `{name}`: `tag`, `branch` and `rev` require `git`");
                }
                bail!("dependency `{name}` needs a `path` or a `git` URL")
            }
        }
    }
}

#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "kebab-case", deny_unknown_fields)]
pub struct BuildConfig {
    #[serde(default)]
    pub shell_escape: bool,
    /// Cache the compiled preamble (pdflatex only). Default: true.
    pub preamble_cache: Option<bool>,
    /// Extra arguments passed to latexmk for every profile.
    #[serde(default)]
    pub latexmk_args: Vec<String>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "kebab-case", deny_unknown_fields)]
pub struct ProfileConfig {
    pub inherits: Option<String>,
    pub class_options: Option<Vec<String>>,
    pub pretex: Option<String>,
    pub synctex: Option<bool>,
    pub shell_escape: Option<bool>,
    pub preamble_cache: Option<bool>,
    pub latexmk_args: Option<Vec<String>>,
}

/// Settings for `quire pack --target <name>`.
#[derive(Debug, Default, Clone, Deserialize)]
#[serde(rename_all = "kebab-case", deny_unknown_fields)]
pub struct TargetConfig {
    /// Build profile to pack (default: `release`).
    pub profile: Option<String>,
    /// Inline `\input`/`\include`d files into the main file.
    #[serde(default)]
    pub flatten: bool,
    /// Remove `%` comments and `comment` environments (default: true).
    pub strip_comments: Option<bool>,
    /// Extra files to ship, relative to the project root (e.g. data read by a package).
    #[serde(default)]
    pub include: Vec<String>,
    /// The TeX Live year arXiv should compile with, and the one the bundle is
    /// verified against (default: arXiv's default).
    pub texlive: Option<u16>,
}

pub const SUPPORTED_TARGETS: [&str; 1] = ["arxiv"];

/// The TeX Live years arXiv offers for new submissions, its default first.
pub const ARXIV_TEXLIVE: [u16; 2] = [2025, 2023];

/// A fully resolved build profile.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Profile {
    pub name: String,
    /// Options passed to the document class (e.g. `draft`).
    pub class_options: Vec<String>,
    /// TeX code run before the main file is read.
    pub pretex: Option<String>,
    pub synctex: bool,
    pub shell_escape: bool,
    pub preamble_cache: bool,
    pub latexmk_args: Vec<String>,
}

pub const BUILTIN_PROFILES: [&str; 2] = ["dev", "release"];

impl Manifest {
    pub fn load(path: &Path) -> Result<Manifest> {
        let text = fs::read_to_string(path).with_context(|| format!("failed to read `{}`", path.display()))?;
        Manifest::parse(&text).with_context(|| format!("failed to parse `{}`", path.display()))
    }

    pub fn parse(text: &str) -> Result<Manifest> {
        let table: toml::Table = toml::from_str(text)?;
        if table.contains_key("package") {
            bail!(
                "[package] is not supported since quire 0.2: any folder of .sty and .cls files works as a dependency\n\
                 help: remove [package]; if this project's own document uses the files in its `tex` folder, add \
                 `styles = {{ path = \"tex\" }}` to [dependencies]"
            );
        }
        if !table.contains_key("document") {
            bail!("quire.toml needs a [document] section");
        }
        let mut manifest: Manifest = toml::from_str(text)?;
        manifest.drop_ignored();
        manifest.validate()?;
        Ok(manifest)
    }

    /// Take out settings that never had an effect, noting each in `ignored`.
    fn drop_ignored(&mut self) {
        let listed: Vec<String> =
            self.dependencies.iter().filter(|(_, d)| d.is_distribution_package()).map(|(n, _)| n.clone()).collect();
        self.dependencies.retain(|_, d| !d.is_distribution_package());
        for name in listed {
            self.ignored.push(format!(
                "ignoring dependency `{name}`: packages of your TeX distribution need no entry, so you can remove it"
            ));
        }
        if self.document.texlive.is_some() {
            self.ignored.push(
                "ignoring `texlive` in [document], which never had an effect; to choose arXiv's TeX Live, \
                 set `texlive` in [target.arxiv]"
                    .into(),
            );
        }
    }

    fn validate(&self) -> Result<()> {
        validate_name(&self.document.name).context("invalid `document.name`")?;
        if let Some(root) = &self.document.root
            && root.components().any(|c| !matches!(c, Component::Normal(_) | Component::CurDir))
        {
            bail!(
                "`document.root` must be a folder inside the project, relative to quire.toml (got `{}`)",
                root.display()
            );
        }
        for (name, dep) in &self.dependencies {
            validate_name(name).with_context(|| format!("invalid dependency name `{name}`"))?;
            dep.to_spec(name)?;
        }
        for (name, target) in &self.target {
            if !SUPPORTED_TARGETS.contains(&name.as_str()) {
                bail!("unknown target `[target.{name}]` (supported: {})", SUPPORTED_TARGETS.join(", "));
            }
            if let Some(year) = target.texlive
                && !ARXIV_TEXLIVE.contains(&year)
            {
                let offered: Vec<String> = ARXIV_TEXLIVE.iter().map(u16::to_string).collect();
                bail!("`texlive = {year}` in [target.{name}]: arXiv offers TeX Live {}", offered.join(" and "));
            }
        }
        for name in self.profile.keys() {
            validate_name(name).with_context(|| format!("invalid profile name `{name}`"))?;
        }
        Ok(())
    }

    /// The project's display name.
    pub fn name(&self) -> &str {
        &self.document.name
    }

    pub fn profile(&self, name: &str) -> Result<Profile> {
        self.profile_inner(name, 0)
    }

    fn profile_inner(&self, name: &str, depth: usize) -> Result<Profile> {
        if depth > 16 {
            bail!("profile `{name}` has an `inherits` cycle");
        }
        let user = self.profile.get(name);
        let mut profile = match name {
            "dev" | "release" => {
                if user.is_some_and(|u| u.inherits.is_some()) {
                    bail!("built-in profile `{name}` cannot use `inherits`");
                }
                Profile {
                    name: name.to_string(),
                    class_options: Vec::new(),
                    pretex: None,
                    synctex: name == "dev",
                    shell_escape: self.build.shell_escape,
                    preamble_cache: self.build.preamble_cache.unwrap_or(true),
                    latexmk_args: Vec::new(),
                }
            }
            _ => {
                let Some(user) = user else {
                    let mut defined: Vec<&str> = BUILTIN_PROFILES.to_vec();
                    defined.extend(self.profile.keys().map(String::as_str).filter(|k| !BUILTIN_PROFILES.contains(k)));
                    bail!("profile `{name}` is not defined (available: {})", defined.join(", "));
                };
                let parent = user.inherits.as_deref().unwrap_or("dev");
                if parent == name {
                    bail!("profile `{name}` inherits from itself");
                }
                self.profile_inner(parent, depth + 1).with_context(|| format!("in profile `{name}`"))?
            }
        };
        profile.name = name.to_string();
        if let Some(user) = user {
            if let Some(v) = &user.class_options {
                profile.class_options = v.clone();
            }
            if let Some(v) = &user.pretex {
                profile.pretex = Some(v.clone());
            }
            if let Some(v) = user.synctex {
                profile.synctex = v;
            }
            if let Some(v) = user.shell_escape {
                profile.shell_escape = v;
            }
            if let Some(v) = user.preamble_cache {
                profile.preamble_cache = v;
            }
            if let Some(v) = &user.latexmk_args {
                profile.latexmk_args = v.clone();
            }
        }
        Ok(profile)
    }
}

/// Names become TeX job names and directory names, so keep them simple.
pub fn validate_name(name: &str) -> Result<()> {
    if name.is_empty() {
        bail!("name cannot be empty");
    }
    if let Some(c) = name.chars().find(|c| !(c.is_ascii_alphanumeric() || *c == '-' || *c == '_')) {
        bail!("`{name}` contains `{c}`; only ASCII letters, digits, `-` and `_` are allowed");
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_full_manifest() {
        let m = Manifest::parse(
            r#"
            [document]
            name = "thesis"
            engine = "lualatex"

            [dependencies]
            lab = { path = "../lab" }
            uni = { git = "https://example.com/uni.git", tag = "v1.2" }

            [profile.draft]
            class-options = ["draft"]
            "#,
        )
        .unwrap();
        let doc = &m.document;
        assert_eq!(doc.engine, Engine::Lualatex);
        assert_eq!(doc.main, PathBuf::from("src/main.tex"));
        assert_eq!(
            m.dependencies["uni"].to_spec("uni").unwrap(),
            DepSpec::Git { url: "https://example.com/uni.git".into(), reference: GitRef::Tag("v1.2".into()) }
        );
        assert_eq!(m.dependencies["lab"].to_spec("lab").unwrap(), DepSpec::Path { path: PathBuf::from("../lab") });
        assert!(m.ignored.is_empty());
    }

    #[test]
    fn settings_without_effect_are_ignored_with_a_warning() {
        let m = Manifest::parse(
            "[document]\nname = \"x\"\ntexlive = \"2025\"\n[dependencies]\nsiunitx = \"*\"\n\
             tikz = { version = \"3\" }\nlab = { path = \"lab\" }\n",
        )
        .unwrap();
        assert_eq!(m.dependencies.keys().collect::<Vec<_>>(), ["lab"]);
        assert_eq!(m.ignored.len(), 3, "{:?}", m.ignored);
        assert!(m.ignored[0].contains("`siunitx`") && m.ignored[1].contains("`tikz`"));
        assert!(m.ignored[2].contains("[target.arxiv]"));
    }

    #[test]
    fn package_sections_say_what_to_do_instead() {
        for text in
            ["[package]\nname = \"x\"\nversion = \"1\"\n", "[document]\nname = \"x\"\n[package]\nname = \"y\"\n"]
        {
            let err = Manifest::parse(text).unwrap_err().to_string();
            assert!(err.contains("not supported since quire 0.2"), "{err}");
            assert!(err.contains("styles = { path = \"tex\" }"), "{err}");
        }
    }

    #[test]
    fn rejects_bad_dependencies() {
        let err = |src: &str| Manifest::parse(src).unwrap_err().to_string();
        let base = "[document]\nname = \"x\"\n[dependencies]\n";
        assert!(err(&format!("{base}a = {{ path = \"p\", git = \"g\" }}")).contains("both"));
        assert!(err(&format!("{base}a = {{ git = \"g\", tag = \"t\", rev = \"r\" }}")).contains("at most one"));
        assert!(err(&format!("{base}a = {{ path = \"p\", tag = \"t\" }}")).contains("only apply"));
        assert!(err(&format!("{base}a = {{ paht = \"p\" }}")).contains("unknown key `paht`"));
        assert!(err(&format!("{base}a = {{ git = \"--upload-pack=touch x\" }}")).contains("start with `-`"));
        assert!(err(&format!("{base}a = {{ git = \"https://e.com/a\", rev = \"--output=x\" }}")).contains("`rev`"));
        assert!(err("[build]\nshell-escape = true").contains("[document]"));
        assert!(err("[document]\nname = \"x\"\nroot = \"../up\"").contains("document.root"));
        assert!(Manifest::parse("[document]\nname = \"x\"\nroot = \".\"").is_ok());
        assert!(
            err("[document]\nname = \"x\"\n[target.arxiv]\ntexlive = 2024")
                .contains("arXiv offers TeX Live 2025 and 2023")
        );
        assert!(Manifest::parse("[document]\nname = \"x\"\n[target.arxiv]\ntexlive = 2023").is_ok());
    }

    #[test]
    fn profiles_inherit_and_override() {
        let m = Manifest::parse(
            r#"
            [document]
            name = "x"
            [build]
            shell-escape = true
            [profile.release]
            latexmk-args = ["-gg"]
            [profile.draft]
            class-options = ["draft"]
            [profile.print]
            inherits = "release"
            class-options = ["twoside"]
            "#,
        )
        .unwrap();
        let dev = m.profile("dev").unwrap();
        assert!(dev.synctex && dev.shell_escape);
        let draft = m.profile("draft").unwrap();
        assert_eq!(draft.class_options, vec!["draft"]);
        assert!(draft.synctex);
        let print = m.profile("print").unwrap();
        assert!(!print.synctex);
        assert_eq!(print.latexmk_args, vec!["-gg"]);
        assert_eq!(print.class_options, vec!["twoside"]);
        assert!(m.profile("nope").unwrap_err().to_string().contains("available: dev, release, draft, print"));
    }

    #[test]
    fn detects_inherit_cycles() {
        let m =
            Manifest::parse("[document]\nname = \"x\"\n[profile.a]\ninherits = \"b\"\n[profile.b]\ninherits = \"a\"\n")
                .unwrap();
        assert!(format!("{:#}", m.profile("a").unwrap_err()).contains("cycle"));
    }
}
