//! Which CI job runs each example directory.
//!
//! When an example gets a new kind of shell, edit `CONFIG` in this file. A new
//! example with known shells does not need a change.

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

pub const CONFIG: Config = Config {
    core_job: "shared",
    shells: &[
        ("Android", "android"),
        ("apple", "apple"),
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
};
