//! Finds the matrix entries of each job in the paths of the example files.

use std::collections::{BTreeMap, BTreeSet};

use serde::Serialize;

use crate::config::{self, Config};

/// The matrix entries of each job, by job name.
pub type Jobs = BTreeMap<String, Vec<Entry>>;

/// One matrix entry of a job.
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub struct Entry {
    pub example: String,
    /// The directory that the entry runs. An entry without a shell uses every
    /// shell of its example.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub shell: Option<String>,
    /// True if the directory is the core crate of the example. Every shell of
    /// the example uses that crate.
    #[serde(skip)]
    pub core: bool,
}

/// Every entry that CI can run.
#[derive(Debug)]
pub struct Entries {
    pub jobs: Jobs,
}

impl Entries {
    /// Finds the entries in `files`, the paths of all files in the examples.
    ///
    /// Each `examples/<example>/<directory>/Justfile` gives one entry. If the
    /// directory also has a `boltffi.toml`, it is the core crate of the example.
    /// If not, it is a shell.
    ///
    /// # Errors
    ///
    /// Returns an error if `config` does not have a job for a shell.
    pub fn discover(files: &[String], config: &Config) -> Result<Self, String> {
        let cores: BTreeSet<_> = files
            .iter()
            .filter_map(|file| example_dir(file, "boltffi.toml"))
            .collect();
        let dirs: BTreeSet<_> = files
            .iter()
            .filter_map(|file| example_dir(file, "Justfile"))
            .collect();

        // A job without entries needs an empty list.
        let mut jobs: Jobs = config
            .shells
            .iter()
            .map(|(_, job)| *job)
            .chain([config.core_job])
            .map(|job| (job.to_owned(), Vec::new()))
            .collect();
        let mut unknown = Vec::new();
        for (example, dir) in dirs {
            let core = cores.contains(&(example, dir));
            let job = if core {
                Some(config.core_job)
            } else {
                let shell = config.shells.iter().find(|(shell, _)| *shell == dir);
                shell.map(|(_, job)| *job)
            };
            let Some(job) = job else {
                unknown.push(format!("examples/{example}/{dir}"));
                continue;
            };
            jobs.entry(job.to_owned()).or_default().push(Entry {
                example: example.to_owned(),
                shell: Some(dir.to_owned()),
                core,
            });
        }
        if !unknown.is_empty() {
            return Err(format!(
                "no job runs {}. Add the directory name to `shells` in {}",
                unknown.join(", "),
                config::PATH
            ));
        }

        for extra in config.extra {
            let entry = Entry {
                example: extra.example.to_owned(),
                shell: extra.shell.map(ToOwned::to_owned),
                core: false,
            };
            jobs.entry(extra.job.to_owned()).or_default().push(entry);
        }
        Ok(Self { jobs })
    }

    pub fn iter(&self) -> impl Iterator<Item = &Entry> {
        self.jobs.values().flatten()
    }

    /// Returns the examples that have an entry.
    pub fn examples(&self) -> BTreeSet<&str> {
        self.iter().map(|entry| entry.example.as_str()).collect()
    }

    /// Tells if `dir` is a shell of `example`.
    pub fn is_shell(&self, example: &str, dir: &str) -> bool {
        self.iter().any(|entry| {
            entry.example == example && entry.shell.as_deref() == Some(dir) && !entry.core
        })
    }
}

/// Splits `examples/<example>/<directory>/<name>` into the example and the
/// directory. A file at another depth does not match.
fn example_dir<'a>(file: &'a str, name: &str) -> Option<(&'a str, &'a str)> {
    let dir = file
        .strip_prefix("examples/")?
        .strip_suffix(name)?
        .strip_suffix('/')?;
    dir.split_once('/').filter(|(_, dir)| !dir.contains('/'))
}
