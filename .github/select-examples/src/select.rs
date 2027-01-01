//! Selects the entries that a list of changed files can affect.
//!
//! A change in a foundation crate is an exception. It affects every entry, but it
//! selects only a part of them. The other entries run after the merge, because a
//! push to master runs every entry.

use std::collections::BTreeMap;
use std::fmt;

use crate::config::Foundation;
use crate::entries::{Entries, Entry, Jobs};
use crate::graph::Graph;

/// Directories that no example uses. `.config/` has the nextest configuration of
/// the root workspace, which nextest does not read in another workspace.
const INERT_DIRS: &[&str] = &[
    "docs/",
    ".vscode/",
    ".config/",
    "contrib/",
    "doctest_support/",
    "examples_support/",
];

/// Files that no example uses. The root `Cargo.lock` is one of them, because
/// each example is a workspace that has its own lockfile.
const INERT_FILES: &[&str] = &[
    "README.md",
    "CONTRIBUTING.md",
    "CODE_OF_CONDUCT.md",
    "LICENSE",
    "Cargo.lock",
    "release.md",
    "renovate.json",
    "typos.toml",
    ".gitignore",
    ".gitattributes",
    ".github/workflows/build.yaml",
    ".github/workflows/pages.yaml",
    "examples/README.md",
];

/// Directories of a root crate that cargo does not build for a dependent.
const INERT_CRATE_DIRS: &[&str] = &["tests/", "benches/"];

#[derive(Clone, Copy, Debug, Default)]
pub struct Options {
    /// Select every entry, whatever the changed files are.
    pub everything: bool,
}

#[derive(Debug)]
pub struct Selection {
    /// The selected entries of every job. A job without selected entries has an
    /// empty list.
    pub jobs: Jobs,
    /// Why the entries are selected, one line for each cause.
    pub reasons: Vec<String>,
}

/// The entries that one changed file selects.
#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
enum Scope<'a> {
    Nothing,
    Everything,
    /// The examples that depend on a root crate.
    Crate(&'a str),
    /// The examples that depend on a foundation crate. Only the full examples
    /// run every entry.
    Foundation(&'a str),
    /// Every entry of an example.
    Example(&'a str),
    /// Every entry of the first example, which depends on the second example.
    Dependent(&'a str, &'a str),
    /// One shell of an example.
    Shell(&'a str, &'a str),
}

impl fmt::Display for Scope<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Nothing => write!(f, "no example uses the file"),
            Self::Everything => write!(f, "any example can use the file"),
            Self::Crate(dir) => write!(f, "root crate {dir}"),
            Self::Foundation(dir) => write!(f, "foundation crate {dir}"),
            Self::Example(example) => write!(f, "example {example}"),
            Self::Dependent(example, used) => {
                write!(f, "example {example}, which uses {used}")
            }
            Self::Shell(example, shell) => write!(f, "shell {example}/{shell}"),
        }
    }
}

/// Selects the entries to run for the changed files.
///
/// The result is the union of what each file selects. File paths are relative
/// to the repository, with `/` as the separator.
pub fn select(
    changed: &[String],
    graph: &Graph,
    entries: &Entries,
    foundation: &Foundation,
    options: Options,
) -> Selection {
    if options.everything {
        return Selection {
            jobs: entries.jobs.clone(),
            reasons: vec!["every entry is requested".to_owned()],
        };
    }

    let mut scopes: BTreeMap<Scope, Vec<&str>> = BTreeMap::new();
    for file in changed {
        for scope in file_scopes(file, graph, entries, foundation) {
            scopes.entry(scope).or_default().push(file);
        }
    }

    let reasons = scopes
        .iter()
        .map(|(scope, files)| {
            let count = entries
                .iter()
                .filter(|entry| selects(*scope, entry, graph, entries, foundation))
                .count();
            let more = match files.len() - 1 {
                0 => String::new(),
                more => format!(" and {more} more"),
            };
            format!("{count:>2} entries: {scope} ({}{more})", files[0])
        })
        .collect();

    let jobs = entries
        .jobs
        .iter()
        .map(|(job, job_entries)| {
            let selected = job_entries
                .iter()
                .filter(|entry| {
                    scopes
                        .keys()
                        .any(|scope| selects(*scope, entry, graph, entries, foundation))
                })
                .cloned()
                .collect();
            (job.clone(), selected)
        })
        .collect();

    Selection { jobs, reasons }
}

/// Finds the scopes of one changed file. A file that no rule describes can
/// affect everything.
fn file_scopes<'a>(
    file: &'a str,
    graph: &'a Graph,
    entries: &Entries,
    foundation: &Foundation,
) -> Vec<Scope<'a>> {
    if INERT_FILES.contains(&file) || INERT_DIRS.iter().any(|dir| file.starts_with(dir)) {
        return vec![Scope::Nothing];
    }

    if let Some((example, rest)) = file
        .strip_prefix("examples/")
        .and_then(|path| path.split_once('/'))
    {
        let own = match rest.split_once('/') {
            Some((dir, _)) if entries.is_shell(example, dir) => Scope::Shell(example, dir),
            _ => Scope::Example(example),
        };
        let dependents = graph
            .dependents(example, file)
            .map(|other| Scope::Dependent(other, example));
        return dependents.chain([own]).collect();
    }

    vec![match graph.crate_of(file) {
        Some((_, rest)) if is_inert_in_crate(rest) => Scope::Nothing,
        Some((dir, _)) if foundation.crates.contains(&dir) => Scope::Foundation(dir),
        Some((dir, _)) => Scope::Crate(dir),
        None => Scope::Everything,
    }]
}

/// Tells if a file of a root crate does not affect the dependents of the
/// crate. `path` is relative to the directory of the crate.
fn is_inert_in_crate(path: &str) -> bool {
    let is_top_level_markdown = path
        .strip_suffix(".md")
        .is_some_and(|name| !name.contains('/'));
    is_top_level_markdown || INERT_CRATE_DIRS.iter().any(|dir| path.starts_with(dir))
}

/// Tells if a changed file with this scope selects `entry`.
fn selects(
    scope: Scope,
    entry: &Entry,
    graph: &Graph,
    entries: &Entries,
    foundation: &Foundation,
) -> bool {
    match scope {
        Scope::Nothing => false,
        Scope::Everything => true,
        Scope::Crate(dir) => graph.uses(&entry.example, dir),
        Scope::Foundation(dir) => {
            graph.uses(&entry.example, dir)
                && (entry.core
                    || foundation.full_examples.contains(&entry.example.as_str())
                    || !entries.has_core(&entry.example))
        }
        Scope::Example(example) | Scope::Dependent(example, _) => entry.example == example,
        Scope::Shell(example, shell) => {
            entry.example == example && entry.shell.as_deref().is_none_or(|own| own == shell)
        }
    }
}
