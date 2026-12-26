//! The path dependencies of the examples.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use serde::Deserialize;

/// The part of the output of `cargo metadata --no-deps` that the graph uses.
#[derive(Debug, Deserialize)]
pub struct Metadata {
    packages: Vec<Package>,
}

#[derive(Debug, Deserialize)]
struct Package {
    manifest_path: PathBuf,
    dependencies: Vec<Dependency>,
}

#[derive(Debug, Deserialize)]
struct Dependency {
    /// `None` is a normal dependency. The other kinds are `dev` and `build`.
    kind: Option<String>,
    /// Only a path dependency has a path.
    path: Option<PathBuf>,
}

/// Which packages each example uses.
///
/// A package is identified by its directory, relative to the repository.
#[derive(Debug)]
pub struct Graph {
    /// The packages of the root workspace.
    crates: BTreeSet<String>,
    /// All packages on which each example depends, directly or through other
    /// packages. They are root crates or packages of the examples.
    uses: BTreeMap<String, BTreeSet<String>>,
}

impl Graph {
    /// Builds the graph from the metadata of the root workspace and of each
    /// example workspace.
    ///
    /// Every kind of dependency counts for the packages of the example itself,
    /// because CI runs their tests. The dev-dependencies of any other package do
    /// not count, because cargo does not build them for a dependent. `crux_core`
    /// has dev-dependencies on `crux_http`, `crux_kv` and `crux_time`. If they
    /// counted, a change in `crux_http` would select every example.
    ///
    /// # Errors
    ///
    /// Returns an error if a path dependency is not a package of one of the
    /// workspaces. The graph cannot tell which entries such a dependency affects.
    pub fn new(
        repo: &Path,
        root: &Metadata,
        examples: &BTreeMap<String, Metadata>,
    ) -> Result<Self, String> {
        // The dependencies that cargo builds for a dependent of each package.
        let mut packages = BTreeMap::new();
        for package in examples.values().chain([root]).flat_map(|m| &m.packages) {
            packages.insert(
                package_dir(repo, package)?,
                path_dependencies(repo, package, false)?,
            );
        }

        let mut uses = BTreeMap::new();
        for (example, metadata) in examples {
            let mut next = Vec::new();
            for package in &metadata.packages {
                next.extend(path_dependencies(repo, package, true)?);
            }
            let mut seen = BTreeSet::new();
            while let Some(dir) = next.pop() {
                let dependencies = packages.get(&dir).ok_or_else(|| {
                    format!("the example `{example}` uses the unknown package `{dir}`")
                })?;
                if seen.insert(dir) {
                    next.extend(dependencies.iter().cloned());
                }
            }
            uses.insert(example.clone(), seen);
        }

        let crates = root
            .packages
            .iter()
            .map(|package| package_dir(repo, package))
            .collect::<Result<_, _>>()?;
        Ok(Self { crates, uses })
    }

    /// Finds the root crate that contains `file`. Returns the directory of the
    /// crate and the path of the file in that directory.
    pub fn crate_of<'a>(&'a self, file: &'a str) -> Option<(&'a str, &'a str)> {
        self.crates
            .iter()
            .find_map(|dir| Some((dir.as_str(), path_in(file, dir)?)))
    }

    /// Tells if `example` depends on the package `dir`, directly or through
    /// other packages.
    pub fn uses(&self, example: &str, dir: &str) -> bool {
        self.uses
            .get(example)
            .is_some_and(|used| used.contains(dir))
    }

    /// Finds the other examples that a change in a file of `example` affects.
    ///
    /// These examples depend on the package of `example` that contains the file.
    /// A file at the top of `example` affects the dependents of all its
    /// packages, because `Cargo.toml` is there.
    pub fn dependents<'a>(
        &'a self,
        example: &'a str,
        file: &'a str,
    ) -> impl Iterator<Item = &'a str> {
        let example_dir = format!("examples/{example}");
        let is_at_top = path_in(file, &example_dir).is_some_and(|rest| !rest.contains('/'));
        self.uses
            .iter()
            .filter(move |(other, used)| {
                *other != example
                    && used.iter().any(|dir| {
                        path_in(file, dir).is_some()
                            || is_at_top && path_in(dir, &example_dir).is_some()
                    })
            })
            .map(|(other, _)| other.as_str())
    }
}

/// Returns the path of `file` in the directory `dir`, or `None` if the file is
/// not in the directory.
fn path_in<'a>(file: &'a str, dir: &str) -> Option<&'a str> {
    file.strip_prefix(dir)?.strip_prefix('/')
}

/// Returns the directories of the path dependencies of `package`.
fn path_dependencies(repo: &Path, package: &Package, dev: bool) -> Result<Vec<String>, String> {
    package
        .dependencies
        .iter()
        .filter(|dependency| dev || dependency.kind.as_deref() != Some("dev"))
        .filter_map(|dependency| dependency.path.as_ref())
        .map(|path| relative(repo, path))
        .collect()
}

fn package_dir(repo: &Path, package: &Package) -> Result<String, String> {
    let manifest = &package.manifest_path;
    let dir = manifest
        .parent()
        .ok_or_else(|| format!("`{}` has no parent directory", manifest.display()))?;
    relative(repo, dir)
}

/// Returns `path` relative to the repository, with `/` as the separator on
/// every platform, as git writes it.
fn relative(repo: &Path, path: &Path) -> Result<String, String> {
    let relative = path
        .strip_prefix(repo)
        .map_err(|_| format!("`{}` is not in the repository", path.display()))?;
    let parts: Vec<_> = relative.iter().map(|part| part.to_string_lossy()).collect();
    Ok(parts.join("/"))
}
