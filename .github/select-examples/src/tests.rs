use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use serde_json::{Value, json};

use crate::config::{self, CONFIG, Config, Extra, Foundation};
use crate::entries::{Entries, Entry};
use crate::graph::{Graph, Metadata};
use crate::select::{Options, Selection, select};
use crate::{Args, example_files, load_graph, parse_args, render};

const REPO: &str = "/repo";

/// A package with its path dependencies, as (kind, directory) pairs.
type Package<'a> = (&'a str, &'a [(Option<&'a str>, &'a str)]);

fn metadata(packages: &[Package]) -> Metadata {
    let packages: Vec<Value> = packages
        .iter()
        .map(|(dir, dependencies)| {
            let mut dependencies: Vec<Value> = dependencies
                .iter()
                .map(|(kind, dir)| json!({ "kind": kind, "path": format!("{REPO}/{dir}") }))
                .collect();
            // A dependency from a registry does not have a path.
            dependencies.push(json!({ "kind": null }));
            json!({
                "manifest_path": format!("{REPO}/{dir}/Cargo.toml"),
                "dependencies": dependencies,
            })
        })
        .collect();
    serde_json::from_value(json!({ "packages": packages })).unwrap()
}

/// The root workspace has the dev-dependencies that point from `crux_core` and
/// `crux_macros` back to the crates that depend on them.
fn root() -> Metadata {
    metadata(&[
        (
            "crux_core",
            &[
                (None, "crux_macros"),
                (Some("dev"), "crux_http"),
                (Some("dev"), "crux_kv"),
                (Some("dev"), "doctest_support"),
            ],
        ),
        (
            "crux_macros",
            &[(Some("dev"), "crux_core"), (Some("dev"), "crux_http")],
        ),
        ("crux_http", &[(None, "crux_core")]),
        ("crux_kv", &[(None, "crux_core")]),
        ("doctest_support", &[(None, "crux_http")]),
    ])
}

fn graph() -> Graph {
    let examples = BTreeMap::from([
        (
            "counter".to_owned(),
            metadata(&[
                ("examples/counter/shared", &[(None, "crux_core")]),
                ("examples/counter/tui", &[(None, "examples/counter/shared")]),
            ]),
        ),
        (
            "http".to_owned(),
            metadata(&[(
                "examples/http/app",
                &[(None, "crux_core"), (None, "crux_http")],
            )]),
        ),
        (
            "notes".to_owned(),
            // The packages of an example use every kind of dependency.
            metadata(&[(
                "examples/notes/shared",
                &[(None, "crux_core"), (Some("dev"), "crux_kv")],
            )]),
        ),
    ]);
    Graph::new(Path::new(REPO), &root(), &examples).unwrap()
}

/// The tests use their own jobs, so that they do not depend on `CONFIG`.
const TEST_CONFIG: Config = Config {
    core_job: "core",
    shells: &[("apple", "apple"), ("tui", "core"), ("web-yew", "web")],
    extra: &[Extra {
        job: "justfiles",
        example: "counter",
        shell: None,
    }],
    foundation: Foundation {
        crates: &["crux_core", "crux_macros"],
        full_examples: &["counter"],
    },
};

const FILES: &[&str] = &[
    "examples/counter/Justfile",
    "examples/counter/apple/Justfile",
    "examples/counter/apple/Kit/Justfile",
    "examples/counter/shared/Justfile",
    "examples/counter/shared/boltffi.toml",
    "examples/counter/tui/Justfile",
    // The core crate of an example can have any name.
    "examples/http/app/Justfile",
    "examples/http/app/boltffi.toml",
    "examples/http/apple/Justfile",
    "examples/notes/shared/Justfile",
    "examples/notes/shared/boltffi.toml",
];

fn discover(files: &[&str]) -> Result<Entries, String> {
    let files: Vec<_> = files.iter().map(ToString::to_string).collect();
    Entries::discover(&files, &TEST_CONFIG)
}

fn entries() -> Entries {
    discover(FILES).unwrap()
}

fn selection(changed: &[&str], options: Options) -> Selection {
    let changed: Vec<_> = changed.iter().map(ToString::to_string).collect();
    select(
        &changed,
        &graph(),
        &entries(),
        &TEST_CONFIG.foundation,
        options,
    )
}

fn name(entry: &Entry) -> String {
    let shell = entry.shell.as_deref().unwrap_or("*");
    format!("{}/{shell}", entry.example)
}

/// Returns the selected entries as sorted `<example>/<shell>` names.
fn selected(changed: &[&str]) -> Vec<String> {
    let selection = selection(changed, Options::default());
    let mut names: Vec<_> = selection.jobs.values().flatten().map(name).collect();
    names.sort();
    names
}

const COUNTER: &[&str] = &[
    "counter/*",
    "counter/apple",
    "counter/shared",
    "counter/tui",
];
const EVERYTHING: &[&str] = &[
    "counter/*",
    "counter/apple",
    "counter/shared",
    "counter/tui",
    "http/app",
    "http/apple",
    "notes/shared",
];
const NOTHING: &[&str] = &[];

#[test]
fn no_changed_files_select_nothing() {
    assert_eq!(selected(&[]), NOTHING);
}

#[test]
fn inert_files_select_nothing() {
    for file in [
        "docs/src/index.md",
        ".vscode/settings.json",
        ".config/nextest.toml",
        "contrib/capabilities/README.md",
        "doctest_support/src/lib.rs",
        "examples_support/api_server/src/main.rs",
        "README.md",
        "Cargo.lock",
        "renovate.json",
        "typos.toml",
        "examples/README.md",
        ".github/workflows/build.yaml",
        ".github/workflows/pages.yaml",
        "crux_http/README.md",
        "crux_core/CHANGELOG.md",
        "crux_core/tests/it/main.rs",
        "crux_http/benches/request.rs",
    ] {
        assert_eq!(selected(&[file]), NOTHING, "{file}");
    }
}

#[test]
fn files_without_a_rule_select_everything() {
    for file in [
        "lib.just",
        "Cargo.toml",
        "rust-toolchain.toml",
        "examples/Justfile",
        "examples/web-shells.oxlintrc.json",
        ".github/workflows/examples.yaml",
        ".github/actions/kache/action.yml",
        ".github/select-examples/src/config.rs",
        "new_crate/src/lib.rs",
        // The names of these paths only start with a known name.
        "crux_http2/src/lib.rs",
        "docs.rs",
        "Cargo.lock.orig",
    ] {
        assert_eq!(selected(&[file]), EVERYTHING, "{file}");
    }
}

#[test]
fn a_shell_file_selects_that_shell_and_the_entry_without_a_shell() {
    assert_eq!(
        selected(&["examples/counter/apple/project.yml"]),
        ["counter/*", "counter/apple"]
    );
    assert_eq!(
        selected(&["examples/http/apple/project.yml"]),
        ["http/apple"]
    );
}

#[test]
fn another_file_of_an_example_selects_every_entry_of_that_example() {
    for file in [
        "examples/counter/Cargo.lock",
        "examples/counter/shared/src/app.rs",
        // This directory has the name of a shell, but it does not have a Justfile.
        "examples/counter/web-yew/src/main.rs",
        "examples/counter/unknown/file",
        // This is a file with the name of a shell.
        "examples/counter/tui",
    ] {
        assert_eq!(selected(&[file]), COUNTER, "{file}");
    }
}

#[test]
fn a_deleted_example_selects_nothing() {
    assert_eq!(selected(&["examples/old/shared/src/lib.rs"]), NOTHING);
}

#[test]
fn a_crate_selects_the_examples_that_use_it() {
    assert_eq!(
        selected(&["crux_kv/src/lib.rs"]),
        ["notes/shared"],
        "an example can use a crate through a dev-dependency"
    );
    for file in [
        "crux_http/Cargo.toml",
        "crux_http/src/lib.rs",
        // Only the Markdown files at the top of a crate are inert.
        "crux_http/src/client.md",
        "crux_http/src/tests/mod.rs",
    ] {
        assert_eq!(selected(&[file]), ["http/app", "http/apple"], "{file}");
    }
}

/// `crux_core` has a dev-dependency on `crux_http`, but a change in `crux_http`
/// does not affect an example that uses only `crux_core`.
#[test]
fn dev_dependencies_of_root_crates_do_not_count() {
    let graph = graph();
    assert!(graph.uses("counter", "crux_core"));
    assert!(!graph.uses("counter", "crux_http"));
    assert!(!graph.uses("counter", "crux_kv"));
}

#[test]
fn dependencies_through_other_packages_count() {
    assert!(graph().uses("counter", "crux_macros"));
}

const FOUNDATION: &[&str] = &[
    "counter/*",
    "counter/apple",
    "counter/shared",
    "counter/tui",
    "http/app",
    "notes/shared",
];

#[test]
fn a_foundation_crate_selects_the_full_examples_and_each_core_crate() {
    for file in ["crux_core/src/lib.rs", "crux_macros/Cargo.toml"] {
        assert_eq!(selected(&[file]), FOUNDATION, "{file}");
    }
}

#[test]
fn a_foundation_crate_selects_an_example_without_a_core_crate() {
    // Without its `boltffi.toml`, `http/app` is a shell, not a core crate.
    let files: Vec<_> = FILES
        .iter()
        .filter(|file| **file != "examples/http/app/boltffi.toml")
        .map(|file| file.replace("http/app/", "http/tui/"))
        .collect();
    let entries = Entries::discover(&files, &TEST_CONFIG).unwrap();
    let selection = select(
        &["crux_core/src/lib.rs".to_owned()],
        &graph(),
        &entries,
        &TEST_CONFIG.foundation,
        Options::default(),
    );
    let http: Vec<_> = selection
        .jobs
        .values()
        .flatten()
        .filter(|entry| entry.example == "http")
        .map(name)
        .collect();
    assert_eq!(http, ["http/apple", "http/tui"]);
}

#[test]
fn a_foundation_crate_does_not_limit_what_other_files_select() {
    assert_eq!(
        selected(&["crux_core/src/lib.rs", "crux_http/src/lib.rs"]),
        EVERYTHING
    );
    assert_eq!(selected(&["crux_core/src/lib.rs", "lib.just"]), EVERYTHING);
}

#[test]
fn a_full_example_that_is_not_in_the_repository_is_an_error() {
    let foundation = TEST_CONFIG.foundation;
    assert_eq!(foundation.check(&entries()), Ok(()));
    // Only the extra entry names `counter` here.
    let entries = discover(&["examples/a/tui/Justfile"]).unwrap();
    assert!(foundation.check(&entries).is_err());
}

#[test]
fn a_change_selects_the_union_of_what_its_files_select() {
    assert_eq!(
        selected(&[
            "docs/src/index.md",
            "crux_kv/src/lib.rs",
            "examples/counter/tui/src/main.rs",
            "examples/http/apple/project.yml",
        ]),
        ["counter/*", "counter/tui", "http/apple", "notes/shared"]
    );
    assert_eq!(selected(&["crux_kv/src/lib.rs", "lib.just"]), EVERYTHING);
}

#[test]
fn the_everything_option_selects_every_entry() {
    let selection = selection(&[], Options { everything: true });
    assert_eq!(selection.jobs, entries().jobs);
}

#[test]
fn the_reasons_name_each_cause() {
    let selection = selection(
        &["crux_kv/src/a.rs", "crux_kv/src/b.rs", "README.md"],
        Options::default(),
    );
    assert_eq!(
        selection.reasons,
        [
            " 0 entries: no example uses the file (README.md)",
            " 1 entries: root crate crux_kv (crux_kv/src/a.rs and 1 more)",
        ]
    );
}

/// The example `outer` nests the package `inner/part`. That package uses
/// `inner/base`, which uses `crux_kv`.
fn nested_graph() -> Graph {
    let examples = BTreeMap::from([
        (
            "inner".to_owned(),
            metadata(&[
                (
                    "examples/inner/part",
                    &[
                        (None, "examples/inner/base"),
                        (Some("dev"), "examples/inner/test_support"),
                        (Some("dev"), "crux_http"),
                    ],
                ),
                ("examples/inner/base", &[(None, "crux_kv")]),
                ("examples/inner/test_support", &[]),
                ("examples/inner/tui", &[(None, "examples/inner/part")]),
            ]),
        ),
        (
            "outer".to_owned(),
            metadata(&[("examples/outer/app", &[(None, "examples/inner/part")])]),
        ),
        (
            "tested".to_owned(),
            metadata(&[(
                "examples/tested/app",
                &[(Some("dev"), "examples/inner/base")],
            )]),
        ),
    ]);
    Graph::new(Path::new(REPO), &root(), &examples).unwrap()
}

#[test]
fn an_example_uses_packages_of_another_example() {
    let graph = nested_graph();
    let selected = |file: &str| {
        let entries = discover(&[
            "examples/inner/part/Justfile",
            "examples/inner/part/boltffi.toml",
            "examples/inner/tui/Justfile",
            "examples/outer/app/Justfile",
            "examples/outer/app/boltffi.toml",
            "examples/outer/apple/Justfile",
            "examples/tested/app/Justfile",
            "examples/tested/app/boltffi.toml",
        ]);
        let selection = select(
            &[file.to_owned()],
            &graph,
            &entries.unwrap(),
            &TEST_CONFIG.foundation,
            Options::default(),
        );
        let mut names: Vec<_> = selection.jobs.values().flatten().map(name).collect();
        names.sort();
        names
    };
    let inner = ["inner/part", "inner/tui"];
    let outer = ["outer/app", "outer/apple"];
    let tested = ["tested/app"];

    // A direct dependency.
    assert_eq!(
        selected("examples/inner/part/src/lib.rs"),
        [&inner[..], &outer].concat()
    );
    // A dependency of the nested package, and a dev-dependency of `tested`.
    assert_eq!(
        selected("examples/inner/base/src/lib.rs"),
        [&inner[..], &outer, &tested].concat()
    );
    // The top of an example has the `Cargo.toml` of the workspace.
    assert_eq!(
        selected("examples/inner/Cargo.toml"),
        [&inner[..], &outer, &tested].concat()
    );
    // A shell that no other example uses.
    assert_eq!(selected("examples/inner/tui/src/main.rs"), ["inner/tui"]);
    // A dev-dependency of the nested package.
    assert_eq!(selected("examples/inner/test_support/src/lib.rs"), inner);
    // The dependency does not go in the other direction.
    assert_eq!(selected("examples/outer/app/src/lib.rs"), outer);
    // A root crate that is used through the nested package.
    assert_eq!(
        selected("crux_kv/src/lib.rs"),
        [&inner[..], &outer, &tested].concat()
    );
    // A root crate that is only a dev-dependency of the nested package.
    assert_eq!(selected("crux_http/src/lib.rs"), inner);
}

#[test]
fn two_examples_can_use_packages_of_each_other() {
    let examples = BTreeMap::from([
        (
            "a".to_owned(),
            metadata(&[
                ("examples/a/app", &[(None, "examples/b/part")]),
                ("examples/a/part", &[(None, "crux_kv")]),
            ]),
        ),
        (
            "b".to_owned(),
            metadata(&[
                ("examples/b/app", &[(None, "examples/a/part")]),
                ("examples/b/part", &[(None, "crux_http")]),
            ]),
        ),
    ]);
    let graph = Graph::new(Path::new(REPO), &root(), &examples).unwrap();
    let dependents = |example, file| graph.dependents(example, file).collect::<Vec<_>>();
    assert_eq!(dependents("a", "examples/a/part/src/lib.rs"), ["b"]);
    assert_eq!(dependents("b", "examples/b/part/src/lib.rs"), ["a"]);
    assert_eq!(dependents("a", "examples/a/app/src/lib.rs"), NOTHING);
    for example in ["a", "b"] {
        assert!(graph.uses(example, "crux_http"), "{example}");
        assert!(graph.uses(example, "crux_kv"), "{example}");
    }
}

#[test]
fn an_unknown_path_dependency_is_an_error() {
    let build = |dependency| {
        let package = ("examples/a/shared", &[(None, dependency)][..]);
        let examples = BTreeMap::from([("a".to_owned(), metadata(&[package]))]);
        Graph::new(Path::new(REPO), &root(), &examples)
    };
    assert!(build("crux_core").is_ok());
    assert!(build("examples/b/shared").is_err());
}

#[test]
fn the_output_has_one_line_for_each_job() {
    let selection = selection(&["examples/counter/Justfile"], Options::default());
    assert_eq!(
        render(&selection.jobs).unwrap(),
        r#"apple=[{"example":"counter","shell":"apple"}]
core=[{"example":"counter","shell":"shared"},{"example":"counter","shell":"tui"}]
justfiles=[{"example":"counter"}]
web=[]
"#
    );
}

#[test]
fn a_directory_with_a_justfile_gives_one_entry() {
    let entries = entries();
    let names = |job: &str| entries.jobs[job].iter().map(name).collect::<Vec<_>>();
    assert_eq!(names("apple"), ["counter/apple", "http/apple"]);
    assert_eq!(
        names("core"),
        ["counter/shared", "counter/tui", "http/app", "notes/shared"]
    );
    assert_eq!(names("justfiles"), ["counter/*"]);
    assert_eq!(names("web"), NOTHING);

    let cores: Vec<_> = entries.iter().filter(|e| e.core).map(name).collect();
    assert_eq!(cores, ["counter/shared", "http/app", "notes/shared"]);
}

#[test]
fn a_shell_without_a_job_is_an_error() {
    let error = discover(&["examples/a/tui/Justfile", "examples/a/web-new/Justfile"]).unwrap_err();
    assert!(error.contains("examples/a/web-new"), "{error}");
    assert!(error.contains(config::PATH), "{error}");
    assert!(!error.contains("tui"), "{error}");
}

#[test]
fn an_example_with_a_crate_but_no_entries_is_an_error() {
    let error = discover(&[
        "examples/a/tui/Cargo.toml",
        "examples/a/tui/Justfile",
        "examples/b/Cargo.toml",
        // A `Justfile` at the top of the example does not give an entry.
        "examples/b/Justfile",
        "examples/c/app/Cargo.toml",
    ])
    .unwrap_err();
    assert!(error.contains("examples/b, examples/c."), "{error}");
    assert!(!error.contains("examples/a"), "{error}");

    // A directory without a crate is not an example.
    assert!(discover(&["examples/images/logo.png", "examples/README.md"]).is_ok());
}

#[test]
fn a_justfile_with_the_wrong_case_is_an_error() {
    let error = discover(&[
        "examples/a/shared/Justfile",
        "examples/a/tui/justfile",
        "examples/b/justfile",
    ])
    .unwrap_err();
    assert!(
        error.contains("examples/a/tui/justfile, examples/b/justfile"),
        "{error}"
    );
    assert!(!error.contains("shared"), "{error}");
}

#[test]
fn the_arguments_name_the_change() {
    let parse = |args: &[&str]| parse_args(args.iter().map(ToString::to_string));
    let changes = |base: &str, head: Option<&str>| Args::Changes {
        base: base.to_owned(),
        head: head.map(ToOwned::to_owned),
    };
    assert_eq!(parse(&["--all"]), Ok(Args::All));
    assert_eq!(parse(&["--base", "a"]), Ok(changes("a", None)));
    assert_eq!(
        parse(&["--base", "a", "--head", "b"]),
        Ok(changes("a", Some("b")))
    );
    for invalid in [
        &[][..],
        &["--base"],
        &["--base", ""],
        &["--base", "a", "--head", ""],
        &["--head", "b"],
        &["--all", "--base", "a"],
        &["--unknown"],
    ] {
        assert!(parse(invalid).is_err(), "{invalid:?}");
    }
}

fn repository() -> &'static Path {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .ancestors()
        .nth(2)
        .unwrap()
}

fn repository_entries() -> Entries {
    let repo = repository();
    Entries::discover(&example_files(repo).unwrap(), &CONFIG).unwrap()
}

#[test]
fn every_example_in_the_repository_uses_the_foundation_crates() {
    let entries = repository_entries();
    let graph = load_graph(repository(), &entries).unwrap();
    let foundation = CONFIG.foundation;
    for example in entries.examples() {
        let cores = entries.iter().filter(|e| e.core && e.example == example);
        assert!(cores.count() <= 1, "{example}");
        for dir in foundation.crates {
            assert!(graph.uses(example, dir), "{example} {dir}");
        }
    }
    assert_eq!(foundation.check(&entries), Ok(()));
}

/// An extra entry names its example and shell in `CONFIG`, so it can become stale.
#[test]
fn every_extra_entry_names_a_directory_in_the_repository() {
    for extra in CONFIG.extra {
        let dir = Path::new("examples")
            .join(extra.example)
            .join(extra.shell.unwrap_or_default());
        assert!(repository().join(&dir).is_dir(), "{}", dir.display());
    }
}

#[test]
fn the_error_messages_name_a_file_in_the_repository() {
    assert!(repository().join(config::PATH).is_file());
}

/// The workflow is regular text, so a YAML parser is not necessary. If the
/// layout of the file changes, these tests fail.
fn workflow() -> String {
    std::fs::read_to_string(repository().join(".github/workflows/examples.yaml")).unwrap()
}

/// Returns the names of the jobs in the workflow.
fn workflow_jobs(workflow: &str) -> BTreeSet<&str> {
    let (_, jobs) = workflow.split_once("\njobs:\n").unwrap();
    jobs.lines()
        .filter_map(|line| line.strip_prefix("  "))
        .filter(|line| !line.starts_with([' ', '#']) && !line.is_empty())
        .map(|line| line.trim_end_matches(':'))
        .collect()
}

/// If a job is in `CONFIG` but not in the workflow, nothing runs its entries.
#[test]
fn the_workflow_uses_the_list_of_every_job() {
    let workflow = workflow();
    let jobs = workflow_jobs(&workflow);
    for job in repository_entries().jobs.keys() {
        assert!(jobs.contains(job.as_str()), "{job}");
        for text in [
            format!("{job}: ${{{{ steps.select.outputs.{job} }}}}"),
            format!("if: needs.changes.outputs.{job} != '[]'"),
        ] {
            assert!(workflow.contains(&text), "{text}");
        }
    }
}

/// If `examples-ok` does not need a job, that job can fail unnoticed.
#[test]
fn the_final_job_needs_every_other_job() {
    let workflow = workflow();
    let (_, needs) = workflow
        .split_once("\n  examples-ok:\n    needs:\n")
        .unwrap();
    let mut needs: BTreeSet<_> = needs
        .lines()
        .map_while(|line| line.strip_prefix("      - "))
        .collect();
    needs.insert("examples-ok");
    assert_eq!(needs, workflow_jobs(&workflow));
}
