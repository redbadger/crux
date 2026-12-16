# Changelog

All notable changes to this project will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.0.0/),
and this project adheres to
[Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [0.19.0-rc0](https://github.com/redbadger/crux/compare/crux_time-v0.18.0...crux_time-v0.19.0-rc0) - 2026-12-16

### 💥 Breaking Changes

- **The `typegen` feature is removed**, together with the serde-based type
  generation in `crux_core` 0.21. Enable this crate's `facet_typegen` feature
  instead. The types that it sends over the bridge already derive `Facet`. See
  [Type generation](https://redbadger.github.io/crux/part-4/typegen.html).

- **The types of `crux_time` are in the `crux_time` namespace.** The operations,
  their outputs and the types in them are in this namespace. The types of the
  deprecated enum API are in it too. Type generation makes one module for each
  namespace, so a shell file that names one of these types must import the
  module:

  - Swift: the target `CruxTime`.
  - Kotlin: the package `<package>.crux_time`.
  - TypeScript: `shared_types/crux_time`.
  - C#: the namespace `<Namespace>.CruxTime`.

  Nothing changes on the wire. See
  [Type generation](https://redbadger.github.io/crux/part-4/typegen.html)
  ([#714](https://github.com/redbadger/crux/pull/714)).

### 🚀 Features

- **`clock::Time::notify_every` starts a repeating timer.** It sends one
  `operation::NotifyEvery` stream request, and the shell answers with the timer's
  `TimerId` once each period. The stream yields `TimerOutcome::Completed` for each
  tick. `TimerHandle::clear` stops the timer, and the stream then yields
  `TimerOutcome::Cleared` and ends:

  ```rust
  use crux_time::{clock::Time, operation};

  #[effect]
  enum Effect {
      NotifyEvery(operation::NotifyEvery),
      Clear(operation::ClearTimer),
  }

  let (ticks, handle) = Time::notify_every(Duration::from_secs(1));
  let command = ticks.then_send(Event::Tick);
  ```

  | Operation | Fields | Output | Kind |
  | --- | --- | --- | --- |
  | `NotifyEvery` | `id: TimerId, period: Duration` | `TimerId` | `Stream` |

  The shell answers with `id` once per period until a `ClearTimer` request for that
  `id` arrives, or until a resolve returns an error.

- **The doc of each operation says what the shell answers with.** A
  `NotifyAt` or `NotifyAfter` answers once, when the timer fires, and can
  still answer after a `ClearTimer` for its id. The core ignores that answer.
  The generated `EffectHandler` shows this doc on the method for each
  operation.

- **One type per time operation, in the new `crux_time::operation` module, and a
  `clock::Time` capability that sends them.** `TimeRequest` has one output type
  (`TimeResponse`) for all four of its variants, so the capability has to check that
  the shell answered the request that it sent:

  ```rust
  // before
  let TimeResponse::Cleared { id } =
      ctx.request_from_shell(TimeRequest::Clear { id }).await
  else {
      panic!("Unexpected response to TimeRequest::Clear");
  };
  ```

  Now each operation is its own type with exactly one output, so the capability
  doesn't have anything to check:

  ```rust
  // after
  use crux_time::{clock::Time, operation};

  #[effect]
  enum Effect {
      TimeNotifyAfter(operation::NotifyAfter),
      TimeClear(operation::ClearTimer),
  }

  let (timer, handle) = Time::notify_after(Duration::from_secs(1));
  ```

  `clock::Time` has the same three methods as the root `Time` (`now`, `notify_at`
  and `notify_after`), with the same signatures. It shares `TimerHandle`,
  `CompletedTimerHandle`, `TimerOutcome`, `TimerId`, `Instant` and `Duration` with
  the root `Time`. Its bounds are per method, so an app's `Effect` has to carry only
  the operations that it uses.

  The new capability keeps the name `Time` and is in the `clock` module, so the two
  capabilities can exist together. `crux_time::Time` is the enum API, and
  `crux_time::clock::Time` is the per-operation API. The next breaking release
  removes the root type and re-exports `clock::Time` in its place. Code that uses
  `crux_time::clock::Time` will not need to change.

  The wire types:

  | Operation | Fields | Output | Kind |
  | --- | --- | --- | --- |
  | `Now` | none | `Instant` | `Request` |
  | `NotifyAt` | `id: TimerId, instant: Instant` | `TimerId` | `Request` |
  | `NotifyAfter` | `id: TimerId, duration: Duration` | `TimerId` | `Request` |
  | `ClearTimer` | `id: TimerId` | `TimerId` | `Request` |

  The shell answers every timer operation (`NotifyAt`, `NotifyAfter` and
  `ClearTimer`) with the bare `TimerId` that came with the operation. The core
  still checks that id against the timer that it started.
  This includes `ClearTimer`, so a clear is the same round trip as with the enum
  API. `TimerHandle::clear` sends an `operation::ClearTimer` request. The timer's
  future resolves with `TimerOutcome::Cleared` when the shell answers that
  request. If a shell's timer
  fires after the core clears it, this is harmless. The core no longer waits for
  that request and ignores the late answer.

  The enum API does not change and still works. An app can use both APIs
  together, and migrate one call at a time. The enum API is deprecated from this
  release, as described below.

### ⚠️ Deprecated

- **The enum-shaped API is deprecated in favour of the per-operation types.** This
  release doesn't remove anything, and nothing changes on the wire for `Time`. Each item
  gives a warning that names its replacement. The next breaking release will remove
  the items.

  | Deprecated | Since | Use instead |
  | --- | --- | --- |
  | `Time` | 0.19.0 | `clock::Time` |
  | `TimeRequest` | 0.19.0 | `operation::{Now, NotifyAt, NotifyAfter, ClearTimer}` |
  | `TimeResponse` | 0.19.0 | `Instant` (for `Now`), `TimerId` (for `NotifyAt`, `NotifyAfter` and `ClearTimer`) |
  | `TimerFuture` | 0.19.0 | nothing (an implementation detail of `Time`, and `clock::Time` doesn't need an equivalent) |

  `TimerHandle`, `CompletedTimerHandle`, `TimerOutcome`, `TimerId`, `Instant` and
  `Duration` are **not** deprecated: both APIs share them.

  A clear works as it always did. `ClearTimer` is a request that the shell answers
  with its `TimerId`, as it answered `TimeRequest::Clear` with `TimeResponse::Cleared`.
  The cleared outcome arrives when the shell answers. If a shell's timer fires after
  the core clears it, this is harmless, because the core ignores the late answer. The
  [migration guide](https://redbadger.github.io/crux/guide/migrate-per-operation-types.html)
  covers the shell side.
## [0.18.0](https://github.com/redbadger/crux/compare/crux_time-v0.17.0...crux_time-v0.18.0) - 2026-08-06

### ⚙️ Miscellaneous Tasks

- Align with `crux_core` 0.20.0. No public API changes. Released in lockstep because each
  capability crate requires a specific `crux_core` minor: a capability left on `crux_core`
  0.19 alongside one on 0.20 would pull two incompatible `crux_core` versions into the
  same tree.
- Dependency updates, and `categories` added to the crate metadata for crates.io.

## [0.17.0](https://github.com/redbadger/crux/compare/crux_time-v0.16.0...crux_time-v0.17.0) - 2026-05-31

### ⚙️ Miscellaneous Tasks

- Align with `crux_core` 0.19.0. No public API changes.
- Internal clippy nursery improvements.
- Dependency updates.

## [0.16.0](https://github.com/redbadger/crux/compare/crux_time-v0.15.0...crux_time-v0.16.0) - 2026-05-07

### ⚙️ Miscellaneous Tasks

- Align with `crux_core` 0.18.0. No public API changes.
- Dependency updates.

## [0.15.0](https://github.com/redbadger/crux/compare/crux_time-v0.14.0...crux_time-v0.15.0) - 2026-03-20

### 🚀 Features

**This is a breaking release.**

- **Command API Support**: Updated to work with the new Command API, removing dependency on the deprecated Capability trait.
- **Enhanced Testing**: Improved testing support with new command-based test helpers.

### ⚙️ Miscellaneous Tasks

- Update to `facet_generate` 0.15, `facet` 0.31, and other Rust dependencies.
- Migrate internal implementation from Capability to Command API.
- Update documentation and examples for Command-based usage.
- Update Rust dependencies and align with `crux_core` 0.17.0.

## [0.14.0](https://github.com/redbadger/crux/compare/crux_time-v0.13.0...crux_time-v0.14.0) - 2025-07-31

### 🚀 Features

- *(crux_core)* Request::split() into a tuple of operation and handle
- *(crux_core)* Facet-based typegen frontend

### ⚙️ Miscellaneous Tasks

- *(crux)* Format fixes

## [0.13.0](https://github.com/redbadger/crux/compare/crux_time-v0.12.0...crux_time-v0.13.0) - 2025-05-27

This is a minor bump because of breaking changes in `crux_core`

### Other

- clippy pedantic

## [0.12.0](https://github.com/redbadger/crux/compare/crux_time-v0.11.0...crux_time-v0.12.0) - 2025-04-09

### Other

- updated the following local packages: crux_core

## [0.11.0](https://github.com/redbadger/crux/compare/crux_time-v0.10.1...crux_time-v0.11.0) - 2025-04-09
Replaces yanked 0.10.1 as that broke typegen on older versions of crux_core.

## [0.10.1](https://github.com/redbadger/crux/compare/crux_time-v0.10.0...crux_time-v0.10.1) - 2025-04-08

Updated to use version 0.13 of [`crux_core`](https://crates.io/crates/crux_core).

## [0.10.0](https://github.com/redbadger/crux/compare/crux_time-v0.9.0...crux_time-v0.10.0) - 2025-03-21

Breaking changes:
  - Introduced `TimerOutcome` to distinguish between timer cancellation and completion

### Other

- Make time effects deterministic, and avoid emitting immediately cancelled ones
- Fix a bug in the command runtime
- Improved panic message
- TimerOutcome should be Clone
- Introduce TimerOutcome and notes example
- add reverse PartialEq for handles
- update tests and examples
- Fix clippys
- Do not leak TimerResponse outside of the capability when using commands
- test cancellation with app

## [0.9.0](https://github.com/redbadger/crux/compare/crux_time-v0.8.3...crux_time-v0.9.0) - 2025-03-17

**This is a breaking-change release**

This release changes the public API of crux_time.

Whilst the protocol over the bridge has not changed, the implementation has been updated
to use `std::time::SystemTime` instead of `crux_time::Instant`
and to use `std::time::Duration` instead of `crux_time::Duration`.

### Other

- add PartialEq and Eq to TimerHandle
- update rust dependencies
- panic on overflow for protocol types
- use `std::time::SystemTime` and `std::time::Duration` in crux_time API

## [0.8.3](https://github.com/redbadger/crux/compare/crux_time-v0.8.2...crux_time-v0.8.3) - 2025-02-18

### Other

- Updates internal tests for error handling when resolving requests

## [0.8.2](https://github.com/redbadger/crux/compare/crux_time-v0.8.1...crux_time-v0.8.2) - 2025-02-03

### Other

- Command interface for crux_time
- Rely on FusedFuture skipping the select branch

## [0.8.1](https://github.com/redbadger/crux/compare/crux_time-v0.8.0...crux_time-v0.8.1) - 2025-01-22

### Other

- update dependencies
- update examples

## [0.8.0](https://github.com/redbadger/crux/compare/crux_time-v0.7.0...crux_time-v0.8.0) - 2025-01-21

### Other

- Integrate Commands into the Core so apps can mix and match
- Update App trait to support Command, fix all tests

## [0.7.0](https://github.com/redbadger/crux/compare/crux_time-v0.6.0...crux_time-v0.7.0) - 2025-01-07

### Breaking change

The API has been improved, which is a breaking change. More details in these PR descriptions:

- [crux_time API improvement](https://github.com/redbadger/crux/pull/284)
- [Cancelling a timer also aborts the cancelled task](https://github.com/redbadger/crux/pull/292)


### Other

- :Now is struct-like
- improve crux_time API
- remove pin_project
- add some more comments
- cancelling a timer also aborts the cancelled task

## [0.6.0](https://github.com/redbadger/crux/compare/crux_time-v0.5.1...crux_time-v0.6.0) - 2024-10-23

### Added

- adds a new `Clear` variant to to the `TimeRequest` `Operation` and augments `NotifyAt` and `NotifyAfter`
  with a `TimerId` to facilitate cancelling requests. This is a breaking change.

### Other

- tidy and docs update
- remove unused test event

## [0.5.1](https://github.com/redbadger/crux/compare/crux_time-v0.5.0...crux_time-v0.5.1) - 2024-10-21

- Fixes a problem building the crate for the `typegen` feature, see https://github.com/redbadger/crux/pull/277

## [0.5.0](https://github.com/redbadger/crux/compare/crux_time-v0.4.4...crux_time-v0.5.0) - 2024-08-13

### Other
- merge 0.8.1 to master

## [0.4.4](https://github.com/redbadger/crux/compare/crux_time-v0.4.3...crux_time-v0.4.4) - 2024-08-12

### Other
- updated the following local packages: crux_core

## [0.4.3](https://github.com/redbadger/crux/compare/crux_time-v0.4.2...crux_time-v0.4.3) - 2024-05-21

### Other

- Release crux_core v0.8.0

## [0.4.2](https://github.com/redbadger/crux/compare/crux_time-v0.4.1...crux_time-v0.4.2) - 2024-05-15

### Other

- remove unused deps

## [0.4.1](https://github.com/redbadger/crux/compare/crux_time-v0.4.0...crux_time-v0.4.1) - 2024-05-14

### Other

- deps
- Merge branch 'master' into relax-callback-bounds
- address comments
- relax vaious func traits from Fn to FnOnce

## [0.4.0](https://github.com/redbadger/crux/compare/crux_time-v0.3.1...crux_time-v0.4.0) - 2024-04-29

### Other

- some better names
- add duration from millis
- update doc comments
- chrono behind feature, more conversions
- add subscribe_instant and subscribe_duration to crux_time

## [0.3.1](https://github.com/redbadger/crux/compare/crux_time-v0.3.0...crux_time-v0.3.1) - 2024-03-24

### Fixed

- fix a link error in README

## [0.3.0](https://github.com/redbadger/crux/compare/crux_time-v0.2.0...crux_time-v0.3.0) - 2024-02-02

### Breaking change

- Output type is now `TimeResponse(String)` (again) instead of
  `TimeResponse(chrono::DateTime<Utc>)`, in order to avoid typegen problems
  (lack of support for generic types).

### Fixed

- fix doc test deps

### Other

- TimeResponse(String) and fix up cat_facts examples
- update `crux_time` to not use generic response type + overall deps
- Export crux_macros from crux_core and change docs
- More human readable change logs

## [0.2.0](https://github.com/redbadger/crux/compare/crux_time-v0.1.8...crux_time-v0.2.0) - 2024-01-26

### Breaking change

- Move to using `chrono::DateTime<Utc>` as representation
- The main method is now called `now` instead of `get` and has a different
  return type

### Other

- Add async API to crux_time

## [0.1.8](https://github.com/redbadger/crux/compare/crux_time-v0.1.7...crux_time-v0.1.8) - 2024-01-11

### Other

- update Cargo.toml dependencies

## [0.1.7](https://github.com/redbadger/crux/compare/crux_time-v0.1.6...crux_time-v0.1.7) - 2023-12-03

### Other

- updated the following local packages: crux_core

## [0.1.6](https://github.com/redbadger/crux/compare/crux_time-v0.1.5...crux_time-v0.1.6) - 2023-11-29

### Other

- update dependencies

## [0.1.5](https://github.com/redbadger/crux/compare/crux_time-v0.1.4...crux_time-v0.1.5) - 2023-10-25

### Other

- versions for compatibility with semver checks
