//! Selects the entries of the `examples` workflow that a change can affect.
//!
//! The `entries` module finds the entries in the paths of the example files,
//! and the `config` module tells which job runs them. The `select` module has the
//! rules. These modules are pure. This file makes the calls to git and cargo.
//!
//! Standard output has one `<job>=<JSON list of entries>` line for each job,
//! in the format of `$GITHUB_OUTPUT`. Standard error tells why the entries are
//! selected.
//!
//! To see what the current branch selects, run `just ci-selection`.

mod config;
mod entries;
mod graph;
mod select;
#[cfg(test)]
mod tests;

use std::collections::BTreeMap;
use std::ffi::OsStr;
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode, Stdio};

use config::CONFIG;
use entries::{Entries, Jobs};
use graph::{Graph, Metadata};
use select::{Options, select};

const USAGE: &str = "usage: select-examples --all | --base <commit> [--head <commit>]

  --all            select every entry
  --base <commit>  select what changed after the merge base with this commit
  --head <commit>  the last commit of the change (default: the working tree)";

/// The changes to examine.
#[derive(Debug, Eq, PartialEq)]
enum Args {
    All,
    Changes { base: String, head: Option<String> },
}

fn main() -> ExitCode {
    match run() {
        Ok(output) => {
            print!("{output}");
            ExitCode::SUCCESS
        }
        Err(message) => {
            // GitHub shows a line that starts with `::error::` as an annotation.
            let on_github = std::env::var_os("GITHUB_ACTIONS").is_some();
            let prefix = if on_github { "::error::" } else { "" };
            eprintln!("{prefix}Cannot select the example entries: {message}");
            ExitCode::FAILURE
        }
    }
}

/// Returns the complete output, so an error leaves standard output empty.
fn run() -> Result<String, String> {
    let args = parse_args(std::env::args().skip(1))?;
    let repo = repository()?;
    let entries = Entries::discover(&example_files(&repo)?, &CONFIG)?;
    CONFIG.foundation.check(&entries)?;

    let (changed, options) = match args {
        Args::All => (Vec::new(), Options { everything: true }),
        Args::Changes { base, head } => (
            changed_files(&repo, &base, head.as_deref())?,
            Options::default(),
        ),
    };
    let graph = load_graph(&repo, &entries)?;
    let selection = select(&changed, &graph, &entries, &CONFIG.foundation, options);

    for reason in &selection.reasons {
        eprintln!("{reason}");
    }
    eprintln!(
        "{} of {} entries are selected",
        selection.jobs.values().flatten().count(),
        entries.iter().count()
    );
    render(&selection.jobs)
}

fn parse_args(args: impl IntoIterator<Item = String>) -> Result<Args, String> {
    let (mut all, mut base, mut head) = (false, None, None);
    let mut args = args.into_iter();
    while let Some(arg) = args.next() {
        let value = match arg.as_str() {
            "--all" => {
                all = true;
                continue;
            }
            "--base" => &mut base,
            "--head" => &mut head,
            _ => return Err(format!("unknown argument `{arg}`\n{USAGE}")),
        };
        // An empty commit name is an error, because git reads `...HEAD` as a
        // valid range without changes.
        *value = Some(
            args.next()
                .filter(|commit| !commit.is_empty())
                .ok_or_else(|| format!("`{arg}` needs a commit\n{USAGE}"))?,
        );
    }
    match (all, base, head) {
        (true, None, None) => Ok(Args::All),
        (false, Some(base), head) => Ok(Args::Changes { base, head }),
        _ => Err(USAGE.to_owned()),
    }
}

/// Writes one line for each job, in the format of `$GITHUB_OUTPUT`.
fn render(jobs: &Jobs) -> Result<String, String> {
    jobs.iter()
        .map(|(job, entries)| {
            serde_json::to_string(entries)
                .map(|list| format!("{job}={list}\n"))
                .map_err(|error| format!("cannot write the entries of `{job}`: {error}"))
        })
        .collect()
}

fn repository() -> Result<PathBuf, String> {
    let output = output(Command::new("git").args(["rev-parse", "--show-toplevel"]))?;
    Ok(PathBuf::from(output.trim_end()))
}

/// Lists the files that changed between the merge base with `base` and `head`.
/// Without a `head`, the list has the changes in the working tree, with the
/// files that git does not track yet.
fn changed_files(repo: &Path, base: &str, head: Option<&str>) -> Result<Vec<String>, String> {
    // A renamed file is a change in two places, so `--no-renames` lists both
    // paths. With `-z`, git does not quote unusual paths.
    let mut diff = Command::new("git");
    diff.current_dir(repo)
        .args(["diff", "--no-renames", "--name-only", "-z"]);
    let mut files = match head {
        Some(head) => output(diff.arg(format!("{base}...{head}")).arg("--"))?,
        None => output(diff.args(["--merge-base", base, "--"]))?,
    };
    if head.is_none() {
        files += &output(Command::new("git").current_dir(repo).args([
            "ls-files",
            "--others",
            "--exclude-standard",
            "-z",
        ]))?;
    }
    Ok(split(&files))
}

/// Lists the files that tell which examples and entries exist. The list includes
/// the files that git does not track yet, but not the ignored files.
fn example_files(repo: &Path) -> Result<Vec<String>, String> {
    // In a pathspec with `glob`, `*` does not match `/`.
    let files = output(Command::new("git").current_dir(repo).args([
        "ls-files",
        "--cached",
        "--others",
        "--exclude-standard",
        "-z",
        "--",
        // A file such as `justfile` is an error, so the list must include it.
        ":(glob,icase)examples/*/Justfile",
        ":(glob,icase)examples/*/*/Justfile",
        ":(glob)examples/*/*/boltffi.toml",
        ":(glob)examples/*/**/Cargo.toml",
    ]))?;
    // git also lists a file that is deleted but not committed.
    let mut files = split(&files);
    files.retain(|file| repo.join(file).is_file());
    Ok(files)
}

/// Splits the output that git writes with `-z`.
fn split(files: &str) -> Vec<String> {
    files
        .split_terminator('\0')
        .map(ToOwned::to_owned)
        .collect()
}

fn load_graph(repo: &Path, entries: &Entries) -> Result<Graph, String> {
    let root = metadata(repo)?;
    let examples = entries
        .examples()
        .into_iter()
        .map(|example| {
            let metadata = metadata(&repo.join("examples").join(example))?;
            Ok((example.to_owned(), metadata))
        })
        .collect::<Result<BTreeMap<_, _>, String>>()?;
    Graph::new(repo, &root, &examples)
}

/// Reads the workspace in `dir`. With `--no-deps`, cargo does not resolve or
/// download the dependencies.
fn metadata(dir: &Path) -> Result<Metadata, String> {
    let output = output(
        Command::new("cargo")
            .args(["metadata", "--no-deps", "--offline", "--format-version=1"])
            .arg("--manifest-path")
            .arg(dir.join("Cargo.toml")),
    )?;
    serde_json::from_str(&output)
        .map_err(|error| format!("cannot parse the metadata of {}: {error}", dir.display()))
}

/// Runs a command and returns its standard output.
fn output(command: &mut Command) -> Result<String, String> {
    let name = command
        .get_args()
        .next()
        .map_or_else(String::new, |arg| arg.to_string_lossy().into_owned());
    let program = OsStr::to_string_lossy(command.get_program()).into_owned();
    let output = command
        .stderr(Stdio::inherit())
        .output()
        .map_err(|error| format!("cannot run `{program} {name}`: {error}"))?;
    if !output.status.success() {
        return Err(format!("`{program} {name}` failed: {}", output.status));
    }
    String::from_utf8(output.stdout)
        .map_err(|error| format!("the output of `{program} {name}` is not UTF-8: {error}"))
}
