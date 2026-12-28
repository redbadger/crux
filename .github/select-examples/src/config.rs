//! Tells which CI job runs each example directory, and which entries a change in
//! a foundation crate selects.
//!
//! When an example gets a new kind of shell, edit `CONFIG` in this file. A new
//! example with known shells does not need a change.

use crate::entries::Entries;

/// The path of this file in the repository, for error messages.
pub const PATH: &str = ".github/select-examples/src/config.rs";

/// The jobs have the names that they have in the `examples` workflow.
#[derive(Debug)]
pub struct Config {
    /// The job that runs the core crate of each example.
    pub core_job: &'static str,
    /// The name of each shell directory, with the job that runs it.
    pub shells: &'static [(&'static str, &'static str)],
    /// The entries that do not follow from the directories of the examples.
    pub extra: &'static [Extra],
    pub foundation: Foundation,
}

/// The one entry of a job that runs more tests of an example.
#[derive(Debug)]
pub struct Extra {
    pub job: &'static str,
    pub example: &'static str,
    /// The shell that the job tests. Without a shell, the job uses every shell
    /// of the example.
    pub shell: Option<&'static str>,
}

/// The crates on which every example depends, and how much a change in one of
/// them selects.
#[derive(Debug)]
pub struct Foundation {
    /// The directories of the crates.
    pub crates: &'static [&'static str],
    /// The examples of which every entry is selected. Of the other examples,
    /// only the core crate is selected. If an example does not have a core
    /// crate, every entry of it is selected.
    pub full_examples: &'static [&'static str],
}

impl Foundation {
    /// Checks that every full example is in the repository. Without this check,
    /// a renamed example would no longer run every entry. A test is not
    /// sufficient. CI does not run the tests of this crate for a change that is
    /// only in the examples.
    pub fn check(&self, entries: &Entries) -> Result<(), String> {
        for example in self.full_examples {
            // An extra entry can name an example that is not in the repository,
            // but it is not a core crate.
            if !entries.has_core(example) {
                return Err(format!(
                    "the full example `{example}` does not have a core crate. \
                     Correct `full_examples` in {PATH}"
                ));
            }
        }
        Ok(())
    }
}

pub const CONFIG: Config = Config {
    core_job: "shared",
    shells: &[
        ("Android", "android"),
        ("apple", "apple"),
        ("cli", "shared"),
        ("tauri", "tauri"),
        ("tui", "shared"),
        ("web-dioxus", "web-dioxus"),
        ("web-leptos", "web-trunk"),
        ("web-nextjs", "web-js"),
        ("web-react-router", "web-js"),
        ("web-yew", "web-trunk"),
        ("windows", "windows"),
    ],
    extra: &[
        Extra {
            job: "windows-android",
            example: "counter",
            shell: Some("Android"),
        },
        Extra {
            job: "windows-justfiles",
            example: "counter",
            shell: None,
        },
        Extra {
            job: "windows-tauri",
            example: "counter",
            shell: Some("tauri"),
        },
    ],
    foundation: Foundation {
        crates: &["crux_core", "crux_macros"],
        full_examples: &["counter", "weather", "notes"],
    },
};
