//! The path dependencies between the root crates and the examples.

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

/// Which root crates each example uses.
///
/// A root crate is identified by its directory, relative to the repository.
#[derive(Debug)]
pub struct Graph {
    /// The direct dependencies of each root crate.
    crates: BTreeMap<String, BTreeSet<String>>,
    /// The root crates on which each example depends directly.
    examples: BTreeMap<String, BTreeSet<String>>,
}

impl Graph {
    /// Builds the graph from the metadata of the root workspace and of each
    /// example workspace.
    ///
    /// Every kind of dependency counts for the packages of an example, because
    /// CI runs their tests. The dev-dependencies of a root crate do not count,
    /// because cargo does not build them for a dependent. `crux_core` has
    /// dev-dependencies on `crux_http`, `crux_kv` and `crux_time`. If they
    /// counted, a change in `crux_http` would select every example.
    ///
    /// # Errors
    ///
    /// Returns an error if a path dependency is not a package of the root
    /// workspace or of the same example. The graph cannot tell which entries
    /// such a dependency affects.
    pub fn new(
        repo: &Path,
        root: &Metadata,
        examples: &BTreeMap<String, Metadata>,
    ) -> Result<Self, String> {
        let root_dirs = package_dirs(repo, root)?;

        let mut crates = BTreeMap::new();
        for package in &root.packages {
            let mut dependencies = BTreeSet::new();
            for dependency in &package.dependencies {
                if dependency.kind.as_deref() == Some("dev") {
                    continue;
                }
                if let Some(path) = &dependency.path {
                    let dir = relative(repo, path)?;
                    if !root_dirs.contains(&dir) {
                        return Err(format!("a root crate has the unknown dependency `{dir}`"));
                    }
                    dependencies.insert(dir);
                }
            }
            crates.insert(package_dir(repo, package)?, dependencies);
        }

        let mut used = BTreeMap::new();
        for (example, metadata) in examples {
            let own_dirs = package_dirs(repo, metadata)?;
            let mut dependencies = BTreeSet::new();
            for dependency in metadata.packages.iter().flat_map(|p| &p.dependencies) {
                if let Some(path) = &dependency.path {
                    let dir = relative(repo, path)?;
                    if root_dirs.contains(&dir) {
                        dependencies.insert(dir);
                    } else if !own_dirs.contains(&dir) {
                        return Err(format!(
                            "the example `{example}` has the unknown dependency `{dir}`"
                        ));
                    }
                }
            }
            used.insert(example.clone(), dependencies);
        }

        Ok(Self {
            crates,
            examples: used,
        })
    }

    /// Finds the root crate that contains `file`. Returns the directory of the
    /// crate and the path of the file in that directory.
    pub fn crate_of<'a>(&'a self, file: &'a str) -> Option<(&'a str, &'a str)> {
        self.crates.keys().find_map(|dir| {
            let rest = file.strip_prefix(dir.as_str())?.strip_prefix('/')?;
            Some((dir.as_str(), rest))
        })
    }

    /// Tells if `example` depends on the root crate `dir`, directly or through
    /// other root crates.
    pub fn uses(&self, example: &str, dir: &str) -> bool {
        let mut seen = BTreeSet::new();
        let mut next: Vec<&String> = self.examples.get(example).into_iter().flatten().collect();
        while let Some(current) = next.pop() {
            if current == dir {
                return true;
            }
            if seen.insert(current) {
                next.extend(self.crates.get(current).into_iter().flatten());
            }
        }
        false
    }
}

fn package_dirs(repo: &Path, metadata: &Metadata) -> Result<BTreeSet<String>, String> {
    metadata
        .packages
        .iter()
        .map(|package| package_dir(repo, package))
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
