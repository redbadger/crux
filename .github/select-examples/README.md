# select-examples

This crate selects the examples that CI tests for a pull request. The `changes` job
of the [`examples` workflow](../workflows/examples.yaml) runs it. The other jobs in
that workflow then test only the selected entries. A push to `master` tests every
entry.

An **entry** is one directory of one example, for example `counter/apple`. For each
entry, CI runs `just <directory>/ci` in the directory of the example.

## See what your branch selects

```sh
just ci-selection
```

The command compares your working tree with `master`. It prints the selected entries,
and the reason for each part of the selection. To compare two commits, give them as
arguments:

```sh
just ci-selection <base> <head>
```

To run every entry on a pull request, give the pull request the label `ci:full`. Then
push a commit or run all jobs again, because a new label does not start a run.

## Add an example

The selector finds the entries in the files of the repository, so there is no list to
update. Use this layout:

```text
examples/my-example/
  Cargo.toml        the workspace of the example
  Justfile
  shared/           the core crate
    boltffi.toml
    Justfile        has a `ci` recipe
  web-leptos/       a shell
    Justfile        has a `ci` recipe
```

- Each directory with a `Justfile` is an entry. The name of the file must be exactly
  `Justfile`, not `justfile`.
- A directory that also has a `boltffi.toml` is the core crate. It can have any name. An
  example that is only a Rust program does not need one.
- Any other entry is a shell. Its name gives the job that runs it. For example, `apple`
  runs on macOS, and `cli` and `tui` run in the job for Rust-only shells.

If a shell has a new name, add the name and its job to `shells` in
[`src/config.rs`](src/config.rs).

An example can use a package from another example. A change in that package then selects
the entries of both examples.

## How a change selects entries

Each changed file selects entries, and CI tests all of them together. The comment at the
top of the [workflow](../workflows/examples.yaml) has the full rules. These are the most
important ones:

| Changed file | Selected entries |
| --- | --- |
| A file in a shell | That shell |
| Any other file in an example | Every entry of the example, and of the examples that use the changed package |
| The source of a crate such as `crux_http` | Every entry of the examples that use the crate |
| The source of `crux_core` or `crux_macros` | Every entry of `counter`, `weather` and `notes`, and the core crate of each other example. If an example does not have a core crate, every entry of it |
| Documentation, or the tests of a root crate | None |
| A file for which there is no rule | Every entry |

## If the selection fails

The `changes` job fails if the selector cannot make a selection. The `examples-ok` check
then fails too, so the pull request cannot merge without a test. The log of the job gives
the reason:

- **`no job runs examples/<example>/<directory>`**: the shell has a name that is not in
  `src/config.rs`.
- **``the name of <file> must be `Justfile` ``**: the file has the name `justfile`. Rename it.
- **`no job runs examples/<example>`**: the example has a crate, but it does not have an
  entry. Change it to the layout in [Add an example](#add-an-example).

## Work on the selector

```sh
just check-ci-selection
```

This command checks the format, runs clippy and runs the tests. `just ci` includes it.

`src/entries.rs` finds the entries, `src/graph.rs` finds the dependencies of the examples,
and `src/select.rs` has the rules. Only `src/main.rs` calls git and cargo.

The crate is its own workspace. It is not published, and it is not part of a Crux release.
