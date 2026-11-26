---
name: crux-core
description: Best practices for the shared Rust core of a Crux app (crates `crux_core`, `crux_http`, `crux_kv`, `crux_time`). Load it before you write, change, review or test core code. This includes the `App` trait, `Event`, `Model`, `ViewModel`, the `#[effect]` enum, `Command` and command builders, capabilities and `#[derive(Operation)]` operations, the effect router, and core unit tests with `EffectTestExt` (`expect_*`, `resolve_*`). It describes the latest Crux patterns on `master`.
---

# Crux shared core: best practices

## Find the right documentation

This skill follows the Crux `master` branch. Look at `crux_core` in the project's
`Cargo.lock`, and read the sources for that version:

| The project uses | Book | API docs | Examples |
| --- | --- | --- | --- |
| a crates.io release | <https://redbadger.github.io/crux/> | `https://docs.rs/crux_core/<version>` | the tag `crux_core-v<version>` |
| a git or path dependency | <https://redbadger.github.io/crux/latest_master/> | <https://redbadger.github.io/crux/latest_master/master_api_docs/crux_core/> | <https://github.com/redbadger/crux/tree/master/examples> |

Releases before 0.21 do not have `#[derive(Operation)]` or operation kinds. If a rule
needs a newer Crux than the project has, tell the user. Do not silently write the older
pattern.

## Terms

| Term | Meaning |
| --- | --- |
| app | The type that implements `App`, with its events, model, view model and effects. It has no side-effects. |
| core | The Rust crate that holds the app, its capabilities and the FFI. |
| shell | The native code (Swift, Kotlin, TypeScript, Rust) that draws the UI and runs effects. |
| event | A value that drives `update`. The shell sends events for user interactions. Commands send events with results. |
| model | The internal state. It never crosses the FFI boundary. |
| view model | The data that the shell renders. `view` makes it from the model. |
| operation | The data for one kind of request to the shell. It has one output type. |
| effect | A variant of the `Effect` enum. It wraps one operation that the app supports. |
| command | A `Command<Effect, Event>`. It is a recipe that emits effects and events. |
| capability | A protocol (operation types) plus a developer API (command builders) for related effects, for example HTTP. |

## 1. The app is pure

- **Do not do I/O in the app.** This includes the network, files, the clock and random
  numbers. Ask for each one with an effect.
- **Put orchestration in the app and execution in the shell.** The app decides what to
  fetch, in which order, and what to do with the result. The shell only performs each
  operation.
- **Do not use Tokio, async-std or other runtime-specific futures in a command.** The
  Crux executor runs only when the shell calls the core, so a foreign future resolves
  late or never. If a crate needs a runtime, refer to section 6.

## 2. The `App` and its types

### Events

- **Name each event for what happened** (`LocationFetched`, `RetryTapped`), not for what
  the app does next.
- **If the app has work to do at launch, give the shell an event for it,** for example
  `Event::Start`. The app does nothing until the shell sends an event.
- **If a shell uses a bridge or type generation, mark internal events with both
  `#[serde(skip)]` and `#[facet(skip)]`.** Internal events carry effect results, and the
  shell never sends them. If a skipped variant holds a type without `Facet` (for example
  `crux_http::Result<..>`), mark that field `#[facet(opaque)]`.
- **Box large payloads** (`WeatherFetched(Box<Result<..>>)`) to keep the enum small.
  Clippy warns about this when it is a problem.
- **Do not call `update` recursively.** To continue with another event, return
  `Command::event(next)`. Crux then sees both updates.

### Model

- **Model the app as state machines.** Use an enum with one variant for each mutually
  exclusive state, and give each variant only the data for that state. Do not use a
  struct with many `Option` fields.
- **Ignore an event that arrives in the wrong state.** Return `Command::done()`, and do
  not panic. A late response can always arrive.
- **Do not derive `Serialize` or `Facet` on the model** unless a feature needs them.

### View model

- **Make the view model what the UI needs.** Format values, flatten nested state and make
  user-facing strings in `view`, so that the shell contains no logic to test. Some shells
  can leave parts of the view model unused.
- **Repeat data in the view model if that helps the shell.** The view model is a direct
  projection of the model, so its parts cannot disagree. The model is the single source
  of truth.

### Types that cross the FFI boundary

These rules apply if a shell uses a bridge or type generation. If only a Rust shell calls
`Core` directly, use `#[effect]` with no argument, and ignore them.

- **Derive `Facet`, `Serialize` and `Deserialize`** on `Event`, `ViewModel`, operations,
  outputs and every type that they contain.
- **Put `#[repr(C)]` on every enum that crosses the boundary.** Facet requires an explicit
  representation.
- **Use `#[effect(facet_typegen)]` on the `Effect` enum.** The macro generates the
  `EffectFFI` impl for the bridge, and registers each operation for type generation.
- **Forward the `facet_typegen` feature in the shared crate,** and make `bin/codegen.rs`
  require it. Without this feature, the generated `EffectFfi` enum does not derive
  `Facet`, and type generation fails. For example:

  ```toml
  [[bin]]
  name = "codegen"
  required-features = ["codegen"]

  [features]
  codegen = ["facet_typegen"]  # plus the dependencies of the codegen binary
  facet_typegen = ["crux_core/facet_typegen"]
  ```

## 3. Effects and capabilities

### The `Effect` enum

- **Give each operation its own variant.** Name the variant for the operation, not for
  the capability (`KvGet(kv::GetValue)`, `KvSet(kv::SetValue)`, not `KeyValue(..)`).
- **List only the operations that the app uses.** The shell then implements only those
  operations.
- **Write a doc comment on each operation type** that states the contract for the shell.
  Type generation copies it onto the matching `EffectHandler` method.

```rust
use crux_kv::operation as kv;

#[effect(facet_typegen)]
pub enum Effect {
    Render(RenderOperation),
    Http(HttpRequest),
    KvGet(kv::GetValue),
    KvSet(kv::SetValue),
    GetLocation(GetLocation),
}
```

### Operations

- **Give each operation exactly one output type and one kind.** With one output for each
  operation, the type checker makes sure that the shell cannot send the wrong answer.
- **Declare them with `#[derive(Operation)]` and
  `#[operation(<kind>, output = <type>)]`.** The kind tells the shell how many times to
  resolve the request:

  | Kind | Shell resolves | Builder | Output |
  | --- | --- | --- | --- |
  | `notify` | never | `Command::notify_shell` | `()` |
  | `request` | exactly once | `Command::request_from_shell` | one value |
  | `stream` | zero or more times | `Command::stream_from_shell` | one value for each item |

  ```rust
  #[derive(Operation, Facet, Clone, Copy, Serialize, Deserialize, Debug, PartialEq, Eq)]
  #[operation(request, output = Option<Location>)]
  pub struct GetLocation;
  ```

- **Run `cargo build`, `cargo test` or `cargo clippy --all-targets` after you change a
  kind.** A wrong builder for a kind fails there, but not in `cargo check` or the editor.
- **Do not use `std::result::Result` as an output.** Type generation cannot emit it.
  Use a two-variant enum in the style of `HttpResult` (`Ok(..)`, `Err(..)`) with
  `#[repr(C)]`. Give it a `From` impl, so that the builder can return a `Result` to app
  code.
- **Put the capability name in each app-defined operation name** (`FetchSecret`, not
  `Fetch`) to avoid name clashes between capabilities.

### Capabilities

- **Use the published capabilities first:** the `crux_core::render` module
  (`RenderOperation`, `render()`), `crux_http`, `crux_kv` and `crux_time`.
- **Write a custom capability when no published one covers the need** (location, secure
  storage, biometrics). A capability is two things: the operation types (the protocol),
  and a small module of builder functions (the API for the app).
- **Return a command builder, not a `Command`,** from a capability function. The caller
  then binds it to its own event with `.then_send(..)`, or awaits it in async code. Make
  the function generic over `Effect` and `Event`:

  ```rust
  #[must_use]
  pub fn get_location<Effect, Event>()
  -> RequestBuilder<Effect, Event, impl Future<Output = Option<Location>>>
  where
      Effect: Send + From<Request<GetLocation>> + 'static,
      Event: Send + 'static,
  {
      Command::request_from_shell(GetLocation)
  }
  ```

- **Wrap a remote API in a typed client module.** It builds the request, sets
  `.expect_json::<T>()`, and uses `.map(..)` to turn the HTTP result into a domain
  `Result<T, DomainError>`. Callers then never see HTTP details.

### Published capabilities: what is easy to get wrong

- **`crux_http`: read a 4xx or 5xx response on the `Err` side.** The capability turns it
  into `HttpError::Http { .. }`, so an `Ok(Response)` never has a 4xx or 5xx status. Get
  the details from the accessors, such as `code()`, `body_json::<T>()` and `header(name)`.
- **`crux_time`: debounce with a timer that you can clear.**
  `crux_time::clock::Time::notify_after(..)` returns a builder and a handle. Keep the
  handle in the model, and call `handle.clear()` before you start a new timer. Handle both
  `TimerOutcome::Completed` and `TimerOutcome::Cleared`.

## 4. Commands

- **Keep an orchestration in one command, unless a step needs the model.** A command can
  chain, combine and race effects, and carry data from one step to the next. Commands
  cannot read or change the model. If a step must read or change the model, send an event,
  and start the next command from `update`.
- **Return `Command::done()`** when there is nothing to do. Call `render()` when the view
  model changes.
- **Combine commands for concurrent work** with `Command::all([..])` or `a.and(b)`.
- **Sequence dependent work** with `.then_request(..)` and `.then_stream(..)` on a
  builder, or with `first.then(second)` on commands. `then` waits for `first` and its
  tasks to finish. It does not wait for the app to process the events of `first`.
- **Transform outputs with `.map(..)` on a builder,** before `.then_send(..)`.
- **Use `Command::new(|ctx| async move { .. })` only when the combinators are not
  enough.** In the task, use `ctx.request_from_shell`, `ctx.send_event` and
  `ctx.spawn`, or turn a builder into a future with `.into_future(ctx)`.
- **Lift the commands of a child module** with `.map_event(ParentEvent::Child)` if the
  child has its own `Event` type, and with `.map_effect(From::from)` if it has its own
  `Effect` type. Do both in the parent.
- **Store an `AbortHandle` to cancel work.** Call `cmd.abort_handle()`, keep the handle in
  the model, and call `abort()` when a new request makes the old one obsolete. An abort
  does not stop work that the shell has already started.
- **Expect stale responses.** Prefer to handle a response so that a late or repeated one
  does no harm. If that is not possible, tag the request, and ignore a response whose tag
  is not current.

## 5. Testing

Testing is the main benefit of Crux. The tests need no mocks, and a full suite runs in
milliseconds.

1. **Test behaviour through `update` first.** Set up a state, send an event, resolve the
   effects that matter, and pass each event that comes back to `update`. Continue for as
   long as it helps to show the behaviour. These are functional tests of the app.
2. **Test closer to the implementation when a case is difficult to reach through
   `update`,** for example an error path in a typed API client. Unit tests of other APIs
   can still be valuable.

### Set-up

```toml
[dev-dependencies]
crux_core = { workspace = true, features = ["testing"] }
```

With the `testing` feature, `#[effect]` generates a test trait for
`Command<Effect, Event>`. The trait is named after the enum, so `Effect` gives
`EffectTestExt`. Import it from the module that defines the enum.

### Example

```rust
#[test]
fn get_fetches_the_count() {
    let app = Counter;
    let mut model = Model::default();

    let mut cmd = app.update(Event::Get, &mut model);
    let event = cmd
        .resolve_http(|request| {
            assert_eq!(request, &HttpRequest::get(API_URL).build());
            HttpResult::Ok(HttpResponse::ok().body(r#"{ "value": 1 }"#).build())
        })
        .expect_event();

    let mut cmd = app.update(event, &mut model);

    cmd.expect_only_render();
    assert_eq!(app.view(&model).text, "1");
}
```

### Rules

- **Call `update` directly** on the app. Do not use `AppTester`.
- **Assert on the operation data,** not only on the effect variant.
- **Write a helper that sets up a known state, or drives a state machine to it,** then
  start each test from there.
- **Test the view model** with `app.view(&model)` and plain equality, or with a snapshot if
  it is large.
- **Resolve an effect with what a real shell sends, and build an event with what the app
  receives.** These can be different types, because a capability can translate the output.
  For example, a shell sends an HTTP 401 as
  `HttpResult::Ok(HttpResponse::status(401).build())`, but the app receives an `Err`. To
  build that event by hand, use `crux_http::testing::rejection(status, body)`.

### Helpers

`EffectTestExt` has these methods for each `Effect` variant, in snake case
(`GetLocation` gives `expect_get_location`):

| Method | What it does |
| --- | --- |
| `expect_<variant>()` | Asserts that the next effect is this variant. |
| `expect_only_<variant>()` | Same, and asserts that no other effects or events remain. |
| `expect_<variant>_with(\|op\| ..)`, `expect_only_<variant>_with(\|op\| ..)` | Same, and gives the operation to a closure. |
| `resolve_<variant>(\|op\| output)` | Takes the next effect, which must be this variant, and resolves it with the output. |
| `then_event(\|ev\| ..)` | Gives the next event to a closure. Not specific to a variant. |

`Command` has these methods:

| Method | What it does |
| --- | --- |
| `expect_effect()`, `expect_one_effect()` | Returns the next effect, or the only effect. |
| `expect_event()`, `expect_one_event()` | Returns the next event, or the only event. |
| `expect_no_effects()`, `expect_no_events()` | Asserts that none are ready now. |
| `expect_done()` | Asserts that the command has finished. |
| `effects()`, `events()` | Iterators, for custom assertions. |

### Deterministic simulation

For more confidence, write a small in-memory implementation of each effect (for
example a `HashMap` for the key-value store). Send random events from a seeded random
number generator, inject errors, and check the app invariants. The seed reproduces each
failure.

When a seed fails, reproduce the failure in a minimal regression test. Do not keep the
seed as the regression test, because a change to the app or the simulator changes what the
seed does.

## 6. Effects handled in Rust

Most apps send every effect to the shell. Before you handle an effect anywhere else, try
a native implementation in each shell, or a custom capability on top of a lower-level one
such as HTTP.

If an effect must be handled in Rust (for example, by a Rust SDK that is not sans-I/O), or
its data must not be serialized (for example, an opaque handle or a large buffer), use the
`EffectRouter` on native targets. On WebAssembly, let the shell handle the effect. Do not
write new effect middleware. Read the "Effect router" chapter of the book and the
`counter-routing` example first.

- **Route effects in the FFI module,** not in the app. The app does not change.
- **Resolve from a background thread,** not inside the routing call. Each resolve can
  produce new effects that go through the same routing closure, so a synchronous resolve
  can recurse.

## Check before you finish

1. The app does no I/O, and each `Effect` variant wraps one operation with one output and
   a kind.
2. If a shell uses a bridge or type generation, internal events are skipped for both serde
   and Facet, and the shared crate forwards the `facet_typegen` feature.
3. Each new behaviour has a test that goes through `update`.
4. `cargo build`, `cargo clippy --all-targets` and the tests pass.
