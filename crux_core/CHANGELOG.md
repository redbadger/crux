# Changelog

All notable changes to this project will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.0.0/),
and this project adheres to
[Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## Unreleased

### 💥 Breaking Changes

- **The core doesn't send a request that nothing waits for.** A request is
  dropped if its future or stream is dropped before the core returns its effects
  to the shell. For example, an event in the same call aborts the command, or the
  future loses a `select`. In 0.20, the shell got the request, and the core
  ignored the answer. `Command::effects` drops these requests too, so a test can
  see fewer effects. Notifications are always sent. If work doesn't need an
  answer, declare its operation as `notify` and send it with `notify_shell`
  ([#677](https://github.com/redbadger/crux/pull/677)).
- **`Command` no longer implements `Stream`.** To consume a command as a stream
  of `CommandOutput` values, call `Command::into_stream`
  ([#645](https://github.com/redbadger/crux/pull/645)).
- **The `Effect` trait has two required methods, `name` and `kind`.** `name`
  returns the name of the effect variant, and `kind` returns the `OperationKind`
  of its request. The `#[effect]` macro writes both, so only an implementation
  that you wrote by hand must change
  ([#645](https://github.com/redbadger/crux/pull/645)).
- **The generated Swift package needs Swift 6.0 (Xcode 16) or later.** It builds
  in the Swift 6 language mode, but an app that depends on it can keep its own
  language mode. Each generated type is now `Sendable`. If your code has a
  `Sendable` extension of a generated type, delete it. A type from an external
  package must be `Sendable` too. If a type has an `i128` or `u128` field, the
  package needs macOS 15, iOS 18, watchOS 11, tvOS 18 or visionOS 2, which you
  set with `Config::builder(..).platform(..)`.
- **A shared type with the name of a generated type is now an error from the
  function that generates the language.** Before, `TypeRegistry::build` returned
  the error. For example, `CodeGenerator::swift` now returns it if a type is
  called `EffectHandler`. A name is reserved only in a language that uses it:
  `IEffectHandler` only in C#, and `FfiBridge` only if you configure `boltffi`.
  In the same way, an effect variant called `OperationKind` is an error only from
  `CodeGenerator::csharp` and `CodeGenerator::typescript`.
- **The C# runtime class `BincodeHelpers` is now called `BincodeContainers`.** If
  your own code uses the class, change the name. If you generate C# and a shared
  type or a variant is called `BincodeContainers`, rename it with
  `#[facet(rename = "...")]`.

### 🚀 Features

- **Commands can check whether an effect has been dispatched.** The
  `ShellRequest` and `ShellStream` returned by `CommandContext` now expose
  `state()`, which returns an `EffectState`. Before cancelling an effect, use
  `state().is_dispatched()` to decide whether the shell needs a cleanup request.
  `state().is_completed()` tells you whether the effect has ended. Both work
  without a runtime observer.
- **A `Core` can report what its runtime does.** Implement
  `CoreRuntimeObserver`, and give it to `Core::with_runtime_observer`. The
  observer is told when each command and each effect starts and ends, when a
  command consumes a stream item, and when a notification is sent. It is also
  told which command caused each event. Commands are named after their events, so
  the event type must implement the new `EventName` trait:

  ```rust
  #[derive(crux_core::macros::EventName)]
  enum Event {
      Increment,
      Set(usize),
  }

  let core: Core<App> = Core::new().with_runtime_observer(MyObserver::new());
  ```

  An app without an observer doesn't need `EventName`. The
  [`counter-observability`](https://github.com/redbadger/crux/tree/master/examples/counter-observability)
  example records the observations as a trace
  ([#645](https://github.com/redbadger/crux/pull/645)).
- **An app can put its effects into handler groups.** An app puts a variant
  of its effect enum into a group with `#[typegen(group = "Store")]`. Type
  generation then emits a `<Group>Handler` for each group (`I<Group>Handler`
  in C#). `EffectHandler` refines (Swift), extends (Kotlin, TypeScript) or
  inherits (C#) these handlers, and declares `render` and the methods of the
  variants in no group. The shell writes one handler type that holds one
  handler for each group and implements the other methods itself. Thus a
  test or a preview can replace one group with a fake. To forward the methods
  of each group, a Swift type conforms to the new `GroupedEffectHandler`
  protocol, and a C# class implements the new `IGroupedEffectHandler`
  interface. The Swift type and the C# class have one property for each
  group. A Kotlin class delegates each group interface with `by`, and
  TypeScript calls the new `groupedEffectHandler` function:

  ```swift
  struct AppEffectHandler: GroupedEffectHandler {
      let network: any NetworkHandler
      let store: any StoreHandler

      func getLocation(_: GetLocation) async -> Location? { /* ... */ }
  }
  ```

  The second argument of `groupedEffectHandler` has the methods of the
  variants in no group, and it can also have `render`. The returned handler
  forwards `render` to it.

  A type that implements all of `EffectHandler` still compiles. If no variant
  is in a group, the generated code does not change. `TypeRegistry::build`
  rejects `Render` in a group. If the handler of a group has the name of a
  registered type, or a name that the shell API uses, the function that
  generates the language returns an error. `CodeGenerator::csharp` also rejects
  a group with the name of a variant in no group. If the effect has groups,
  `CodeGenerator::typescript` rejects a registered type called `Pick` in the
  namespace of the effect.
  `EffectBuilder::group` records the group, and `EffectVariantMeta` has a new
  `group` field. See the
  [effect groups RFC](https://redbadger.github.io/crux/rfcs/effect-groups.html)
  ([#669](https://github.com/redbadger/crux/pull/669)).

### 🐛 Bug Fixes

- **An error in the types or in their names doesn't remove the output of an
  earlier run.** Type generation now checks both before it empties the output
  directory.
- **The generated C# project can now reference the `BoltFFI` package.**
  `FfiBridge.cs` uses `CoreFfi`, which is in the `NuGet` package that
  `boltffi pack csharp` builds, so the generated project did not compile until
  the shell added that reference itself. Name the package with
  `BoltFfi::csharp_package(id, version)`
  ([#624](https://github.com/redbadger/crux/issues/624)).
- **Type generation now removes the files of an earlier run.** A file that a
  generator stopped writing stayed in the output directory, and the shell build
  still compiled it. Swift now replaces `<package_name>` in the output directory,
  Kotlin and C# also replace the runtime (`com/novi` and `Facet/Runtime`), and
  TypeScript replaces the whole output directory. If you keep your own files in
  one of these folders, move them out before you run type generation. If the
  TypeScript output directory has files, but not the `package.json` of an
  earlier run, type generation returns an error and doesn't delete anything
  ([#696](https://github.com/redbadger/crux/issues/696)).
- **The generated Swift `EffectDispatcher` no longer has an unused `resolve`
  local when every effect is a notification.** Xcode warned about it
  ([#620](https://github.com/redbadger/crux/issues/620)).
- **A type generation error now has one `type generation failed:` prefix and
  doesn't end with a type name.** `TypeRegistry::register_app` and the code of
  `#[effect]` wrapped an error that already had the prefix, so the prefix
  repeated. The message of `register_type` also ended with the name of the type
  again ([#739](https://github.com/redbadger/crux/issues/739)).
- **`crux_core::macros` is now available whenever the `crux_macros` feature is on.**
  The re-export depended on the `default` feature. A crate that set
  `default-features = false` and enabled `crux_macros` did not get the module.
- **The generated TypeScript package now depends on `@boltffi/runtime` at an
  exact version.** The package that `boltffi pack wasm` writes accepts any
  version of the runtime, so `pnpm install` took the newest one. When
  `@boltffi/runtime` 0.33.0 was published, the wasm module of an app on
  `boltffi` 0.32.1 failed to load with "BoltFFI ABI version mismatch". If
  `BoltFfi` names a TypeScript package, type generation now adds
  `@boltffi/runtime` at `DEFAULT_BOLTFFI_RUNTIME_VERSION` (0.32.1). If your
  app links a different version of `boltffi`, set the same version with
  `BoltFfi::typescript_runtime`.
- **Kotlin: an effect with a variant named like the effect compiles.** The class
  of the variant `Effect` in `enum Effect` is now `Effect.Effect_`, as in C#
  ([redbadger/facet-generate#303](https://github.com/redbadger/facet-generate/issues/303)).
  The generated `operationKind` property, `EffectDispatcher` and `Core` refer to
  the class by that name. The Bincode variant index does not change.
- **Kotlin: an effect variant with the name of a keyword compiles.** The method
  of `EffectHandler` for a variant named `Class` or `Object` was `class` or
  `object`, which Kotlin doesn't accept. The name is now escaped with
  backticks, for example `` `class` ``.
- **C#: an effect variant named `When` compiles.** In
  `EffectDispatcher.Dispatch`, the variable of each `case` had the name of the
  effect variant, and `when` starts a guard there. The variable is now always
  `variant`.
- **The executor no longer evicts a task that is woken by another thread at the
  end of a poll.** If nothing can wake a suspended task, the executor evicts it.
  The executor checked for a wake and for remaining wakers in two steps. If the
  task was woken by another thread between the two steps, it was evicted without
  an error and didn't complete
  ([#577](https://github.com/redbadger/crux/issues/577)).

### ⚙️ Miscellaneous Tasks

- **Facet type generation now requires `facet_generate` 0.24.** If your app
  depends on `facet_generate` directly, use the same version.

## [0.21.0](https://github.com/redbadger/crux/compare/crux_core-v0.20.0...crux_core-v0.21.0) - 2026-09-06

### 💥 Breaking Changes

- **The serde-based type generation is removed.** The `typegen` feature, the
  `crux_core::type_generation::serde` module and its `crux_core::typegen`
  alias, `Operation::register_types`, the `Export` derive and
  `#[effect(typegen)]` are all gone, along with the `serde-generate`,
  `serde-reflection` and `include_dir` dependencies and the bundled
  `typegen_extensions/` runtimes.

  Facet type generation (`facet_typegen`) has been the documented path since
  0.19 and is now the only one. To move over: enable `facet_typegen` in place
  of `typegen`, derive `Facet` on the types that cross the bridge, write
  `#[effect(facet_typegen)]` on the effect enum, and generate from
  `TypeRegistry` and `CodeGenerator` as described in
  [Type generation](https://redbadger.github.io/crux/part-4/typegen.html). `#[effect(typegen)]` is now a compile
  error that says as much, so a crate still on the old path cannot silently
  lose its generated types.

  Nothing about the facet path changes in this release, and
  `Operation::register_types_facet` keeps its name. This closes the last phase
  of the [type generation RFC](https://redbadger.github.io/crux/rfcs/typegen.html):
  retiring the legacy backend.

### 🚀 Features

- **Every request now says how many times it expects to be resolved.** The core
  has always known — `notify_shell` builds a request nothing will answer,
  `request_from_shell` one that takes a single response, `stream_from_shell` one
  that takes a sequence — but there was no way to ask. The new `OperationKind`
  makes it explicit:

  ```rust
  pub enum OperationKind { Notify, Request, Stream }
  ```

  and it can be read wherever a request is held:

  ```rust
  // the typed lane
  let kind = handle.kind();                // OperationKind

  // inside effect middleware
  let kind = resolver.kind();              // OperationKind
  ```

  The middleware one closes a gap: `EffectResolver`'s documentation has always
  said to call `resolve` once for a one-shot effect and repeatedly for a
  streaming one, without offering any way to tell which you were holding.

- **Operations can declare their operation kind.** `Operation` gains a `KIND`
  associated constant, and the new `crux_core::operation` module the three
  marker traits that go with it:

  ```rust
  use crux_core::{OperationKind, capability::Operation, operation};

  impl Operation for Publish {
      type Output = ();
      const KIND: Option<OperationKind> = Some(OperationKind::Notify);
  }

  impl operation::Notify for Publish {}
  ```

  An operation that declares a kind can only be sent with the constructor that
  matches it — `notify_shell` for `Notify`, `request_from_shell` for `Request`,
  `stream_from_shell` for `Stream`. The wrong one is a compile error:

  ```text
  error[E0080]: evaluation panicked: this operation does not declare
  OperationKind::Request; send it with notify_shell or stream_from_shell instead
  ```

  The check is a constant evaluated after monomorphisation, so it is reported
  when the code is built — by `cargo build`, `cargo test` or
  `cargo clippy --all-targets` — rather than by `cargo check`.

  `RenderOperation` now declares `Notify`. Everything else is unchanged:
  `KIND` defaults to `None`, which means "the call site decides", so every
  existing `Operation` implementation keeps compiling and keeps behaving
  exactly as it did. Nothing changes on the wire, and no generated shell code
  changes.

- **`#[derive(Operation)]` is re-exported as `crux_core::macros::Operation`.**
  It writes the `Operation` implementation, the `KIND` constant and the marker
  trait for you, so a capability author declares an operation in one place:

  ```rust
  use crux_core::macros::Operation;

  #[derive(Operation, Facet, Debug, Clone, Serialize, Deserialize)]
  #[operation(request, output = GetResult)]
  pub struct Get {
      pub key: String,
  }
  ```

  See the `crux_macros` changelog for the full description.

- **`TypeRegistry::register_effect` records what type generation needs to know
  about each effect variant** — the kind it declares and the type its request
  resolves with — and `CodeGenerator::effects` reads it back:

  ```rust
  let generator = TypeRegistry::new().register_app::<App>()?.build()?;
  let variants = &generator.effects()[0].variants;
  // ident: "Get", kind: Some(OperationKind::Request), output: Some(TypeName("GetResult"))
  ```

  `#[effect(facet_typegen)]` calls it for you.

- **Type generation now emits the operation kinds and a typed effect handler API
  for every shell language.** Facet type generation (`facet_typegen`) adds
  these declarations alongside the generated `Effect`, in Swift, Kotlin,
  TypeScript and C#. A shell implements the handler; the dispatcher resolves
  each request for it, so there is no `resolve` left to call the wrong number of
  times or with bytes of the wrong type — a notification is not resolved at
  all, a request once with whatever the handler returned, and a stream once per
  item its sink receives.

  Swift:

  ```swift
  public enum OperationKind: Hashable, Sendable { case notify, request, stream }

  extension Effect {
      public var operationKind: OperationKind? { /* ... */ }
  }

  public struct EffectSink<Item>: Sendable { public func send(_ item: Item) }

  public protocol EffectHandler: Sendable {
      func render(_ operation: RenderOperation)
      func http(_ operation: HttpRequest) async -> HttpResult
      func subscribe(_ operation: Subscribe, into sink: EffectSink<Message>)
  }

  public struct EffectDispatcher: Sendable {
      public init(handler: any EffectHandler,
                  resolve: @escaping @Sendable (UInt32, [UInt8]) -> Void)
      public func dispatch(_ request: Request)
  }
  ```

  TypeScript:

  ```typescript
  export type OperationKind = "notify" | "request" | "stream";
  export function effectOperationKind(effect: Effect): OperationKind | undefined;

  export interface EffectHandler {
      render(operation: RenderOperation): void;
      http(operation: HttpRequest): Promise<HttpResult>;
      subscribe(operation: Subscribe, sink: EffectSink<Message>): void;
  }

  export class EffectDispatcher {
      constructor(handler: EffectHandler,
                  resolve: (id: uint32, bytes: Uint8Array) => void);
      public dispatch(request: Request): void;
  }
  ```

  Kotlin gets `enum class OperationKind`, a `val Effect.operationKind` extension
  property, `fun interface EffectSink<in T>`, an `EffectHandler` interface
  whose request methods are `suspend`, and
  `class EffectDispatcher(handler, resolve)` with `suspend fun dispatch`. C#
  gets `enum OperationKind`, an `OperationKind?` property on the `Effect` record,
  `IEffectSink<in T>`, `IEffectHandler` with `Task<T>` request methods, and
  `sealed class EffectDispatcher`.

  An operation that declares no kind keeps the shape it has today: its handler
  method is handed the request id and a `resolve` callback taking raw bytes, so
  a shell can adopt the handler API before every capability it uses has
  migrated.

  This is purely additive — nothing that was generated before has changed, and
  a shell that matches on `Effect` and calls `resolve` by hand carries on
  working. If the handler API is in the way, turn it off with
  `CodeGenerator::without_effect_handlers()`; `OperationKind` and the
  `operationKind` accessor are emitted regardless, because a shell dispatching
  by hand still has to know how many times to resolve each effect. The
  generated names (`OperationKind`, `EffectSink`/`IEffectSink`,
  `EffectHandler`/`IEffectHandler`, `EffectDispatcher`) are now reserved:
  `TypeRegistry::build` reports an error if a shared type or an effect variant
  claims one. For a variant, the check uses the name that each language emits,
  so `operation_kind` and `#[facet(rename = "operation_kind")]` are rejected
  too: C# spells both as the record `OperationKind`.

  The plugins use the `after_type` plugin hook of `facet_generate`, which
  fires for every top-level type, and the helpers that it exposes for them.

- **Type generation also emits a shell-side `Core`.** With the handler API in
  place, what every shell still wrote by hand was the same loop: serialize the
  `Event`, call the core's `update`, deserialize the `Requests`, re-read the view
  on `Render`, dispatch the rest, and on each resolve call the core's `resolve`
  and loop over what it returns. Beside `EffectHandler` and `EffectDispatcher`,
  every generated package now carries a `CoreBridge` protocol/interface
  (`ICoreBridge` in C#) over bytes — `update(event)`, `resolve(id, output)` and
  `view()` — and a `Core` that owns that loop. The shell writes a few-line
  adapter from BoltFFI's `CoreFfi` to `CoreBridge` (or a fake, for previews and
  tests), an `EffectHandler` for the platform work, and is done.

  Swift:

  ```swift
  public protocol CoreBridge: Sendable {
      func update(_ event: [UInt8]) -> [UInt8]
      func resolve(_ id: UInt32, _ output: [UInt8]) -> [UInt8]
      func view() -> [UInt8]
  }

  @available(macOS 14.0, iOS 17.0, tvOS 17.0, watchOS 10.0, *)
  @Observable @MainActor public final class Core {
      public private(set) var view: ViewModel
      public init(bridge: any CoreBridge, handler: any EffectHandler)
      public func update(_ event: Event)
      public func process(_ requests: [Request])
      public func process(bytes: [UInt8])
  }
  ```

  The Swift `Core` is `@Observable`, so a SwiftUI shell puts it in the
  environment and reads `core.view`; it alone requires iOS 17 / macOS 14,
  while the handler API keeps its iOS 13 / macOS 10.15 bar. Kotlin gets
  `interface CoreBridge` and `class Core(bridge, handler, scope:
  CoroutineScope)` exposing `val view: StateFlow<ViewModel>`; TypeScript gets
  `interface CoreBridge` and `class Core(bridge, handler, onView)` with
  `update`, `process(requests)` and `processBytes(bytes)`; C# gets
  `ICoreBridge` and `sealed class Core(bridge, handler)`, which implements
  `INotifyPropertyChanged` and raises `PropertyChanged` for `View`, with
  `Update` and two `Process` overloads. `process(bytes)` is there for the
  requests middleware pushes to the shell asynchronously.

  `Core` handles `Render` itself — it re-reads the view, holds it and
  publishes it — so **`EffectHandler.render` now has a default that does nothing**
  in all four languages (a Swift protocol extension, a Kotlin or C# default
  method, an optional member in TypeScript). Implement it only if you drive
  `EffectDispatcher` without `Core`. `Core` is emitted only when the effect
  enum has a `crux_core::render::RenderOperation` variant;
  `CodeGenerator::without_core()` turns it off and leaves the handler API, and
  `without_effect_handlers()` turns off both. `Core`, `CoreBridge` and
  `ICoreBridge` join the reserved names. The generated Kotlin needs
  `kotlinx-coroutines-core`, so add it to the Gradle module that compiles it.

  Kotlin type generation no longer writes a `build.gradle.kts` into the
  generated directory, and it removes a file that an earlier version wrote.
  Kotlin 2.4 tries to compile a `.kts` file in a source directory as a script,
  so that file broke shells that add the generated directory to `srcDirs`.

  `TypeRegistry::register_app` now records the app's `Event` and `ViewModel`
  types as an `AppMeta`, read back with `CodeGenerator::app()`, and
  `EffectVariantMeta` gains `render: bool`.

- **Type generation can bridge `Core` to BoltFFI's bindings itself.** Tell the
  `CodeGenerator` where BoltFFI put its output and the adapter is generated
  too, so a shell constructs `Core` from nothing but its `EffectHandler`:

  ```rust,ignore
  TypeRegistry::new().register_app::<App>()?.build()?.boltffi(
      BoltFfi::new()
          .swift("Shared")                                        // import Shared, ../Shared
          .kotlin()                                               // CoreFfi is in the generated package
          .typescript("shared", PackageLocation::Path("../pkg".into()))
          .csharp(),                                              // CoreFfi is in the generated namespace
  )
  ```

  Each language is opted in on its own; one you do not name is unchanged. For
  a named language the generated module gains `FfiBridge` — `CoreBridge` over
  `CoreFfi`, with the Swift `Data` conversion and `@unchecked Sendable` where
  they belong — and `Core` gains `Core(handler:)` in Swift, `Core(handler,
  scope)` in Kotlin, `static async create(handler, onView)` in TypeScript
  (it awaits the wasm module's `initialized` promise) and `Core(handler)` in
  C#. `BoltFfi::class(..)` renames the exported class; `swift_package(..)`,
  `kotlin_package(..)` and `csharp_namespace(..)` cover non-default layouts.
  `CoreBridge` and the two-argument constructors are still emitted for fakes
  and for FFI shapes the bridge does not cover, such as the middleware
  examples' `CoreFfi::new(shell)`.

  Two build consequences. The generated Swift package now depends on BoltFFI's
  (`.package(path: "../Shared")` and the product on its target) and needs a
  `platforms:` floor no lower than that package's, set with
  `Config::builder(..).platform(".iOS(.v16)")`, a new `Config` setting that
  works with or without the bridge; your app target no longer has to link the
  BoltFFI package directly. The generated TypeScript `package.json` depends on
  the wasm package, so run `boltffi pack wasm` before typegen. `FfiBridge`
  joins the reserved names, and a `boltffi(..)` configuration with no `Core`
  to bridge (`without_core()`, no registered app, or no `Render` variant) is
  an error rather than a no-op. Requires `facet_generate` with the
  companion-file and manifest hooks.

- **Each `EffectHandler` method carries the doc comment of its operation.**
  Type generation writes the doc of the operation type on its method in the
  generated `EffectHandler`, in Swift, Kotlin, TypeScript and C#. A capability
  states its contract with the shell in that doc, so the shell author reads
  it where they implement the method. `EffectBuilder::variant` reads the doc
  from the operation's `Shape`, so it now requires `Op: Facet`. Every
  operation that an effect carries already implements `Facet`.

- **Request ids are structured, so a bad resolve says what is wrong with it.**
  An `EffectId` was a bare counter. The bridge now encodes into each id the
  effect variant the request carries, whether the shell resolves it once or
  many times, and a sequence number that is not reused when the request
  completes. Id `0` is reserved: every notification is issued that one id, and
  nothing is stored for it. The layout is private to the bridge and may change
  in any release; a shell resolves with the id exactly as it arrived.

  **`EffectId`'s field is private.** An FFI bridge that wraps the `u32` its
  shell passes back writes `EffectId::from(id)` instead of `EffectId(id)`.
  There is no way to read the number back out: it is opaque, and only good for
  handing back to the bridge. On the wire the id is still a plain `u32`.

  The bridge checks each id before it deserializes anything, and
  `ResolveError` gains three variants to report what it finds:

  ```text
  Attempted to resolve a request that is not expected to be resolved.  // id 0
  `shared::Effect` has only 2 variants, but response id 0x09000001 carries variant 9.
  Request 1 expects `Http` (variant 0), but response id 0x01000001 carries `Render` (variant 1).
  Request 1 expects the Request kind, but response id 0x00800001 carries the Stream kind.
  ```

  `WrongEffect` carries both sides as `EffectVariant { index, name }`, and
  `NoSuchEffect` names the effect type.

  `NotFound` now means only what it says — never issued, or already resolved.
  Resolving a notification used to report `NotFound` and now reports
  `ResolveError::Never`. `ResolveError` is also `#[non_exhaustive]`, so later
  additions are not breaking.

  `EffectFFI` gains a defaulted `variant_index()` method, a `VARIANT_COUNT`
  constant and a `variant_name(index)` function, all of which `#[effect]`
  overrides; a hand-written implementation keeps compiling, its ids simply
  carry variant index zero, and its errors number variants instead of naming
  them.

- **`CodeGenerator::typescript_version` sets the TypeScript version of the
  generated package.** `CodeGenerator::typescript` writes `typescript` as the
  dev dependency in the `package.json` of the generated package. Then it builds
  the package with that TypeScript version. The new builder method sets the
  range, for example `.typescript_version("^7.1.0")`. The default range is
  `^7.0.2` (it was `^5.8.3`), which agrees with the web shells in the examples.
  The constant `DEFAULT_TYPESCRIPT_VERSION` holds the default range.

### 🐛 Bug Fixes

- **Two shared types that generate the same name are now an error.** The type
  registry used to keep whichever it met first and drop the other without a
  word, so an app's own `ListKeys` beside `crux_kv`'s `ListKeys` produced a
  single generated `ListKeys` and shells that failed to compile far from the
  cause ([#601](https://github.com/redbadger/crux/issues/601)). `TypeRegistry`
  now rejects the pair at registration, naming both Rust types and the fix:
  rename one with `#[facet(rename = "...")]` or give it its own namespace. This
  holds for types registered directly, and for types reached through a field
  or variant. The check lives in `facet_generate` ([redbadger/facet-generate#137](https://github.com/redbadger/facet-generate/pull/137)).
- **`CodeGenerator::typescript` fails when `pnpm install` or `tsc` does.** It
  ran both on the generated package but ignored their exit status, so a module
  that didn't type-check was only noticed by the shell's build
  ([#602](https://github.com/redbadger/crux/issues/602)). It now returns the
  new `TypeGenError::CommandFailed`, with the command and its exit status.
  Their output is still printed, so `tsc`'s diagnostics appear above the
  error. If the generated `package.json` depends on a package that hasn't
  been built yet, such as a BoltFFI wasm package, build that first:
  `pnpm install` failing is now an error too.
- **A type that only the generated shell API names is imported (Swift,
  TypeScript).** The effect dispatcher and `EffectHandler` name each
  operation's output, and `Core` names the app's event and view model. When
  one of those lived in a namespace nothing else in the app module referred
  to, the generated Swift had no `import` or target dependency for it, and the
  TypeScript no `import * as`, so neither built
  ([#614](https://github.com/redbadger/crux/issues/614)). The plugins now
  declare those types to `facet_generate`, which adds the import, and in Swift
  includes the dependency in its check for cycles between targets
  ([redbadger/facet-generate#173](https://github.com/redbadger/facet-generate/pull/173)).

- **The bridge ignores a late item for a stream.** If the core no longer
  listens to a stream, `Bridge::resolve` returns `Ok(())` for a new item on
  that stream. Before, it returned `ResolveError::FinishedMany`. An FFI
  wrapper usually panics on an error, so a timer tick that arrived after a
  clear, or any item after an abort, crashed the core. A malformed item is
  still an error. `Request::resolve` in a Rust shell still returns
  `ResolveError::FinishedMany`.
- **C#: an effect with a variant named like the effect builds.** C# does not
  let a nested type have the name of the type that holds it (CS0542). The
  record of the variant `Effect` in `enum Effect` is now `Effect.Effect_`
  ([redbadger/facet-generate#270](https://github.com/redbadger/facet-generate/issues/270)).
  The generated `OperationKind` property, `EffectDispatcher` and `Core` refer
  to the record by that name. The Bincode variant index does not change.
- **C#: an effect with a name that is not in `UpperCamelCase` builds.** The
  record of the effect `my_effect` is `MyEffect`
  ([redbadger/facet-generate#289](https://github.com/redbadger/facet-generate/issues/289)).
  The generated `OperationKind` property, `EffectDispatcher` and `Core` refer
  to the record by that name.

### ⚙️ Miscellaneous Tasks

- **Facet type generation now requires `facet_generate` 0.22.7.** Only the
  `facet_typegen` feature is affected; every other feature of this crate is
  unchanged.
- Requires `crux_macros` 0.11, which carries `#[derive(Operation)]`.
- Released in lockstep with `crux_http` 0.21, `crux_kv` 0.15 and `crux_time`
  0.19. The two capability crates deprecate their enum APIs in favour of the
  per-operation types; see their changelogs and the
  [migration guide](https://redbadger.github.io/crux/guide/migrate-per-operation-types.html).

## [0.20.0](https://github.com/redbadger/crux/compare/crux_core-v0.19.0...crux_core-v0.20.0) - 2026-08-06

### 💥 Breaking Changes

- **`crux_core::effects::EffectId` is renamed to `ParkedEffectId`.** There were two public
  types called `EffectId`, and they are not interchangeable:

  | | `crux_core::bridge::EffectId` | was `crux_core::effects::EffectId<T>` |
  | --- | --- | --- |
  | Shape | `pub struct EffectId(pub u32)` | opaque `u64`, phantom-typed by `Op::Output` |
  | Contents | a slab index | slab index **and** generation |
  | Used by | every shell, on the serialized lane | the `Parked` lane only |

  A shell wiring up both lanes needs both in scope, so one of them has to be aliased —
  as `crux_core`'s own routing test had to do. The `Parked` one is renamed because it is
  the newer of the two (0.19.0), is used by no example, and reaches only the handful of
  people using a custom FFI lane; `EffectId` stays the name of the id in `Request`, which
  every integration already writes as `EffectId(id)`.

  If you resolve a parked request, rename the type at your call site — the API is
  otherwise unchanged:

  ```rust
  // before
  use crux_core::effects::EffectId;
  camera.resolve(EffectId::from_raw(id), output)?;

  // after
  use crux_core::effects::ParkedEffectId;
  camera.resolve(ParkedEffectId::from_raw(id), output)?;
  ```

  Nothing crosses the FFI differently: `bridge::EffectId` is `#[serde(transparent)]` and
  `#[facet(transparent)]`, so generated Swift, Kotlin, TypeScript and C# see a plain
  `u32` and are unaffected by either name.

### 🐛 Bug Fixes

- **A resolved request's `EffectId` is no longer handed to a later request.** Ids were
  slab indices, and the slab reused an index as soon as its request completed. If a shell
  resolved an id twice — a retry, a race, a bug — the second resolve landed on whichever
  unrelated request had inherited the slot. When the two outputs happened to deserialize
  compatibly, which two HTTP requests generally do, it succeeded silently and delivered
  one request's response to another.

  Ids are now issued in ascending order and not reused, so resolving a completed request
  is a lookup miss:

  ```
  Err(BridgeError::ProcessResponse(ResolveError::NotFound(id)))
  ```

  Nothing changes for a shell that resolves each request once. The counter wraps after
  `u32::MAX` requests and steps over any id still outstanding, so a live request cannot
  be displaced even then. `EffectId` is unchanged on the wire — still a transparent
  `u32` — so no generated types or shell code are affected.

  This also removes the `EffectId overflow` panic: ids are `u32` by construction rather
  than a `usize` slab index narrowed on the way out.

- **Fire-and-forget requests no longer accumulate in the bridge registry.** Every effect
  was registered so that the shell could resolve it later, but a fire-and-forget request
  — `Render`, most of all — has no continuation and is never resolved, and only a resolve
  removed an entry. So each one occupied a registry slot for the life of the process:
  five `Trigger` events in a row produced render ids `[0, 1, 2, 3, 4]`, never reusing a
  slot, because none was ever freed. An app rendering ten times a second leaked roughly a
  megabyte a day.

  Such a request now takes an id, as before, but stores nothing.

  The observable difference is the error from resolving one. It used to report

  ```
  Attempted to resolve a request that is not expected to be resolved.
  ```

  and now reports

  ```
  Request with id 0 not found.
  ```

  `ResolveError::Never` is therefore no longer reachable through the bridge; it remains
  in the enum, and is still produced by the `Core` API. Only a shell resolving an id it
  was never meant to resolve sees either message.

  Streaming requests still hold their entry after the stream ends — the registry is not
  told when a `Many` finishes. That needs `ResolveSerialized` to report completion, and
  is left for its own change.

### ⚙️ Miscellaneous Tasks

- **Now requires `facet_generate` 0.19 and `facet` 0.46.5** (were 0.17 and 0.44), under
  the `facet_typegen` feature. This is what the release is for: 0.19.0 requires
  `facet_generate ^0.17`, so a project wanting a newer `facet_generate` of its own would
  resolve two incompatible copies of it in one tree. The upgrade itself needed no source
  changes, and generated Swift, Kotlin, C# and TypeScript are byte-for-byte unchanged.

  Note that `facet` is pinned exactly (`=0.46.5`), because `facet_generate` 0.19 pins it
  too. Anything else in your tree that depends on `facet` has to agree, or you get two
  `facet_core` versions and a confusing `Facet<'_> is not satisfied` error rather than a
  version conflict.
- The `crux_platform` reference is gone from the README; the crate is deprecated and no
  longer part of Crux.

### 📝 Documentation

- **The "Integrating with a Shell" section of the crate docs has been rewritten.** It
  described a UniFFI workflow — `uniffi_macros::include_scaffolding!`, a hand-written
  `.udl` file, `lazy_static!`, `Core::new::<Capabilities>()` and the `Bridge` methods
  deprecated in 0.17.0 — none of which is how you integrate a Crux core any more. It now
  shows the `Bridge`'s `update`/`resolve`/`view` methods wrapped for BoltFFI, matching
  `examples/counter`. The example was `rust,ignore`, which is how it rotted; it is now a
  compiled doctest.
- The same section of the README is updated to match, along with the `App::update`
  signature (which lost its `caps` argument several releases ago) and the docs on
  `App::Effect` (which still pointed at the removed `Effect` derive macro rather than
  `#[effect]`).
- Dependency updates, and `categories` added to the crate metadata for crates.io.

## [0.19.0](https://github.com/redbadger/crux/compare/crux_core-v0.18.0...crux_core-v0.19.0) - 2026-06-08

### 🚀 Features

- **Effect Routing** ([#514](https://github.com/redbadger/crux/pull/514)): A new
  `EffectRouter` type replaces effect middleware, enabling type-based, per-effect dispatching
  without requiring every effect to pass through the serialisation bridge. You implement the
  `Routes<App>` trait to wire up one or more *lanes*, then wrap your `Core` with
  `EffectRouter::new`. Three built-in lane types are provided:
  - `Serialized` — the standard serialised FFI lane, equivalent to the existing bridge
  - `Parked` — parks requests by `EffectId` for effects that are awkward to serialise
    (e.g. opaque pointer handles passed across the FFI boundary)
  - `Buffer` — accumulates requests in a buffer for synchronous drain-and-handle; useful
    in tests and for in-process Rust handlers

  Follow-up effects produced when a request is resolved are automatically re-routed through
  the same closure, keeping routing policy consistent across the full effect chain. A new
  `counter-routing` example demonstrates the API end-to-end, including a `Random` effect
  handled entirely in Rust without crossing the FFI boundary.

### ⚠️ Breaking Changes

- **BoltFFI replaces UniFFI for FFI binding generation**: All examples and shell
  templates have been migrated from UniFFI to [BoltFFI](https://www.boltffi.dev/).
  If you are currently generating cross-language FFI bindings with UniFFI, you will
  need to migrate:
  1. Install the CLI: `cargo install boltffi_cli`
  2. Add a `boltffi.toml` to your shared crate describing your targets
  3. Replace your `uniffi-bindgen` calls with `boltffi pack <target>` (e.g.
     `boltffi pack apple`, `boltffi pack android`, `boltffi pack wasm`)

  App-type generation (Swift/Kotlin/TypeScript structs for `Event`, `ViewModel`,
  etc.) remains a separate step via `cargo run --bin codegen --features facet_typegen`.

- **`cli` feature and `crux_core::cli` removed**: The `cli` feature (which
  re-exported `crux_cli`) is no longer available. The `crux_cli` crate itself
  has been removed from the workspace. Use BoltFFI for binding generation and
  `facet_typegen` for type generation instead.

- **Rustdoc-based type generation removed**: The `crux codegen` command (which
  used rustdoc JSON to derive types) has been removed along with `crux_cli`. The
  facet-based typegen (`facet_typegen` feature) remains the supported path.

### ⚠️ Deprecated

- **UniFFI compatibility bindgen**: `crux_core::bindgen` and the `bindgen` /
  `uniffi_compat_bindgen` features are deprecated. Kotlin bindgen functionality
  has been moved from `crux_cli` into `crux_core` behind these features solely as
  a migration aid. Use `boltffi pack android` instead.

### ⚙️ Miscellaneous Tasks

- Internal clippy nursery improvements.
- Dependency updates.

## [0.18.0](https://github.com/redbadger/crux/compare/crux_core-v0.17.0...crux_core-v0.18.0) - 2026-05-07

### 🚀 Features

- **Fluent effect test assertions**: The `#[effect]` macro (from `crux_macros`) now generates a
  `<Effect>TestExt` trait on `Command<Effect, Event>` with fluent, chainable assertion and
  resolution methods per effect variant:
  - `expect_<effect>(&mut self) -> &mut Self` — assert the next effect is of this type and chain
  - `expect_<effect>_with(&mut self, |op| ...) -> &mut Self` — assert and inspect the operation
  - `expect_only_<effect>(&mut self)` — assert this is the only remaining effect or event
  - `expect_only_<effect>_with(&mut self, |op| ...)` — assert, inspect, and assert done
  - `resolve_<effect>(&mut self, |op| output) -> &mut Self` — assert, resolve, and chain
  - `then_event(&mut self, |ev| ...) -> &mut Self` — assert and inspect the next event

  These helpers are compiled in only when the `testing` feature is enabled on `crux_core`.

- **C# typegen on `facet_generate` backend**: `CodeGenerator::csharp(&Config)` is now available
  on the `facet_generate` typegen backend, producing an MSBuild project targeting `net10.0` with
  a `CommunityToolkit.Mvvm` base reference and a Bincode serialization runtime.

### ⚠️ Breaking Changes

- **`testing` feature required for cross-crate test helpers**: Testing helpers are now gated
  behind the `testing` feature flag. If your integration tests (`tests/*.rs`) call `crux_core`
  test helpers or use the generated `<Effect>TestExt` trait, add `features = ["testing"]` to
  your `crux_core` dev-dependency:
  ```toml
  [dev-dependencies]
  crux_core = { version = "0.18.0", features = ["testing"] }
  ```

- **`facet_generate` 0.17 — remove `.add_runtimes()`**: Runtime installation is now handled
  automatically. Remove `.add_runtimes()` from any `Config::builder(...)` chain in your
  `codegen.rs`. The `typegen.swift`, `typegen.kotlin`, `typegen.typescript`, and `typegen.csharp`
  call sites are unchanged.

- **`typegen_extensions/` no longer read from disk**: Templates for the `serde` typegen backend
  are now embedded in the library at compile time, enabling codegen in sandboxed builds (e.g.
  Bazel). Any `typegen_extensions/` directory placed next to your `build.rs` to override
  templates is no longer honored.

### ⚙️ Miscellaneous Tasks

- Updated to `facet_generate` 0.17.
- Dependency updates.

## [0.17.0](https://github.com/redbadger/crux/compare/crux_core-v0.16.2...crux_core-v0.17.0) - 2026-03-20

### 🚀 Features

**This is a breaking release.**

#### Major Breaking Changes:

- **Removed Capability API**: The legacy Capability trait and all related machinery has been removed. Apps must now use the `Command` API exclusively.
- **Bridge API Changes**: Merged `Bridge` and `BridgeWithSerializer` into a single `Bridge` type with unified serialization support. Several methods have been deprecated:
  - `process_event(&self, event: &[u8]) -> Result<Vec<u8>, BridgeError>` → Use `update(&self, event: &[u8], requests_out: &mut Vec<u8>) -> Result<(), BridgeError>`
  - `handle_response(&self, id: u32, output: &[u8]) -> Result<Vec<u8>, BridgeError>` → Use `resolve(&self, id: u32, output: &[u8], requests_out: &mut Vec<u8>) -> Result<(), BridgeError>`
  - `view(&self) -> Result<Vec<u8>, BridgeError>` → Use `view(&self, view_out: &mut Vec<u8>) -> Result<(), BridgeError>`
- **Effect Middleware**: Enhanced effect middleware support with proper handling of stream requests and multiple resolutions.
- **`Core::new_with`**: Support passing `App` and `Model` objects to construct the `Core`, instead of requiring `Default` implementations. The `App` trait no longer requires `Default`, and `App::Model` no longer requires `Default`. `Core::new()` and `Core::default()` still require both bounds. ([#488](https://github.com/redbadger/crux/pull/488))
- **Expose `AbortHandle`**: `AbortHandle` is now re-exported from `crux_core::command` for use in cancelling spawned command tasks. ([#498](https://github.com/redbadger/crux/pull/498))

#### New Features:

- **Unified Bridge**: Simplified bridge interface with better error handling and serialization support.
- **Enhanced Command Testing**: Comprehensive new testing API for commands:
  - `take_effects<P>(&mut self, predicate: P) -> VecDeque<Effect>` - Extract effects matching a predicate from `Update`, leaving non-matching effects
  - `take_effects_partitioned_by<P>(&mut self, predicate: P) -> (VecDeque<Effect>, VecDeque<Effect>)` - Split all effects into matching and non-matching groups
  - `expect_effect(&mut self) -> Effect` - Assert command has at least one effect and return it
  - `expect_one_effect(&mut self) -> Effect` - Assert command has exactly one effect and return it (improved error messages)
  - `expect_event(&mut self) -> Event` - Assert command has at least one event and return it  
  - `expect_one_event(&mut self) -> Event` - Assert command has exactly one event and return it (improved error messages)
  - `expect_no_effects(&mut self)` - Assert command has no effects
  - `expect_no_events(&mut self)` - Assert command has no events
  - `expect_done(&mut self)` - Assert command is complete (no effects or events)
  - **Deprecated**: `AppTester` is now deprecated in favor of direct Command API testing
- **Improved Effect Middleware**: Better support for streaming responses and request/response splitting.
- **CLI Improvements**: Breaking changes to `crux_cli` bindgen arguments - `--kotlin` and `--swift` now accept optional output directories and at least one bindgen language is required.

#### Developer Experience:

- **Kotlin Support**: Added support for generating idiomatic Kotlin bindings with exhaustive `when` statements for enums.
- **C# Typegen Support**: Added C# code generation support to the older `serde_generate` typegen backend. C# support for the newer `facet_generate` backend is planned for 0.18.
- **Facet Integration**: Updated to work with `facet_generate` 0.15 and `facet` 0.31.
- **Documentation**: Aligned deprecation messages and improved example apps.

### 🐛 Bug Fixes

- **Middleware: prevent stack overflow on synchronous resolve**: Replaced the trampoline-based approach with a new `EffectResolver` API. Middleware must now dispatch work asynchronously — calling `EffectResolver::resolve()` synchronously inside `try_process_effect` will panic. This prevents stack overflows when middleware resolves effects on the same call stack. ([#493](https://github.com/redbadger/crux/issues/492))
- **Middleware: thread ID guard for WASM compatibility**: Use thread ID check instead of thread-local storage to prevent false panics from fast async resolvers on the same thread (e.g. `spawn_local` on WASM). ([#497](https://github.com/redbadger/crux/pull/497))

### ⚠️ Breaking Changes

- **`EffectMiddleware` trait redesigned**: The trait is now `EffectMiddleware: Send + Sync` (no longer generic over `Effect`). The method `try_process_effect_with` has been replaced by `try_process_effect(&self, operation: Self::Op, resolver: EffectResolver<...>)`. The framework now extracts the operation from the effect before calling the middleware.
- **`App` trait**: `App` no longer requires `Default`, and `App::Model` no longer requires `Default`. If you relied on these bounds, use `Core::new()` (which still requires them) or switch to `Core::new_with(app, model)`.
- **Removed `erased_serde` dependency**: The bridge no longer uses `erased_serde`. The `FfiFormat` concept has been unified and `ResolveSerialized` is now generic over it, allowing generic deserialization without type erasure. Custom `Deserializer` support (e.g. `serde_json::Value`) has been removed in favor of bytes only.

### ⚙️ Miscellaneous Tasks

- Update to `facet_generate` 0.15, `facet` 0.31, and other Rust dependencies.
- Relax version requirements for better compatibility.
- Fix for new lint introduced in Rust 1.93.
- Update Rust dependencies.

## [0.16.2](https://github.com/redbadger/crux/compare/crux_core-v0.16.1...crux_core-v0.16.2) - 2025-12-15

### 🐛 Bug Fixes

- Fixes [an issue](https://github.com/redbadger/crux/issues/464) where Facet attributes were not being copied onto the Effect FFI enum.

## [0.16.1](https://github.com/redbadger/crux/compare/crux_core-v0.16.0...crux_core-v0.16.1) - 2025-09-01

### 🚀 Features

- adds support for generating foreign types in Kotlin. The generated code is idiomatic and clean (and passes `ktlint` checks). Using Kotlin instead of Java can be more ergonomic with, for example, exhaustive `when` statements for enums.
- crux_core/command: Keep Command pending if a context is alive [#423](https://github.com/redbadger/crux/pull/423)
- impl Clone for RequestHandle to allow streaming responses from middleware [#424](https://github.com/redbadger/crux/pull/424)
- crux_core/command: Clear spawn_queue when a command is aborted [#425](https://github.com/redbadger/crux/pull/425)
- Updated Android projects in examples. Includes newer dependencies and updating gradle files in `counter-next` to Kotlin.

## [0.16.0](https://github.com/redbadger/crux/compare/crux_core-v0.15.0...crux_core-v0.16.0) - 2025-07-31

### 🚀 Features

#### Highlights:
* Effect middleware - https://github.com/redbadger/crux/pull/368
* Request handle and splitting - https://github.com/redbadger/crux/pull/376
* `then_notify` and `NotifyBuilder` - https://github.com/redbadger/crux/pull/380
* A new Weather example (iOS only for now)
* The Capability API is now deprecated - https://github.com/redbadger/crux/pull/402
* Relaxed Serialize bound in Core - https://github.com/redbadger/crux/pull/413 + https://github.com/redbadger/crux/pull/414
* Adds support for facet-based typegen, with module support in Swift, Java and TypeScript.
For and example on how to use facet-based typegen, see the [`crux_counter` example](https://github.com/redbadger/crux/tree/master/examples/counter-next) and the [`facet-generate` crate](https://github.com/redbadger/facet-generate). Proper documentation is coming soon.

#### More details:
- *(crux_core)* Request::split() into a tuple of operation and handle
- *(crux_core)* Introduce Resolvable trait, and make `RequestHandle` public
- *(crux_core)* Add `then_notify` and `build` methods to `*Builder`
- *(crux_core)* Facet-based typegen frontend
- *(crux_macros)* Be explicit in effect macro about typegen kind
- *(crux_core)* Facet typegen with module support

### 🐛 Bug Fixes

- *(crux_cli)* Remove need for env::set_var as unsafe in 2024 edition
- *(crux_core)* Pass facet-typegen feature through core to macros
- *(crux)* Fix tests for all feature combinations

## [0.15.0](https://github.com/redbadger/crux/compare/crux_core-v0.14.0...crux_core-v0.15.0) - 2025-05-27

This is a breaking change, due to additional information being reported for `TypeGen` errors.

### Other

- Add `#[track_caller]` to `resolve_to_event_then_update`
- remove need for nightly on new typegen
- clippy pedantic

## [0.14.0](https://github.com/redbadger/crux/compare/crux_core-v0.13.1...crux_core-v0.14.0) - 2025-04-09

### Breaking Change

The `effect!` function macro has been replaced with an `#[effect]` attribute proc macro.

It also expects you to opt into foreign type generation using `#[effect(typegen)]` attribute on your Effect enum.

This is to allow the macro to be used in applications that either have a Rust shell, don't use the builtin typegen _or_  use the new typegen (from #217) by using `#[effect]` (without any arguments).

e.g. with typegen:

```rust
#[effect(typegen)]
pub enum Effect {
    Render(RenderOperation),
    Http(HttpRequest),
    ServerSentEvents(SseRequest)
}
```

or, without typegen:

```rust
#[effect]
pub enum Effect {
    Render(RenderOperation),
    Http(HttpRequest),
    ServerSentEvents(SseRequest)
}
```

### Added

- *(macros)* [**breaking**] effect! macro is now #[effect] attribute macro

### Other

- clippy and doc warnings

## [0.13.1](https://github.com/redbadger/crux/compare/crux_core-v0.13.0...crux_core-v0.13.1) - 2025-04-08

Patch release to update dependency on `crux_macros` to 0.5.0

## [0.13.0](https://github.com/redbadger/crux/compare/crux_core-v0.12.2...crux_core-v0.13.0) - 2025-04-08

### Breaking Changes

`Command::notify_shell()` now returns a `NotificationBuilder` rather than a `Command` so that it can be used in sync _and_ async contexts. See [#338](https://github.com/redbadger/crux/pull/338).

### Other Changes

There is a new [`effect!`](https://docs.rs/crux_macros/latest/crux_macros/macro.effect.html) macro that improves the ergonomics of writing Crux apps significantly. Instead of creating a `Capabilities` struct and applying the `Effect` and `Export` derive macros, you can just wrap an Effect enum with the `effect!` macro and specify the unit type `()` as the `Capabilities` associated type (which will be deprecated soon) on your `App` trait implementation.

A bug was fixed in the Command executor which caused some tasks to stall under rare circumstances. See [#339](https://github.com/redbadger/crux/pull/339) for more details.

### Changes

- fix doc tests
- Adapt docs to Command API being default
- NotificationBuilder
- Fix an executor bug
- add note about capabilities deprecation in guide
- improve effect macros and docs
- typos
- register effects through register_app
- move register_types from Capability to Operation, remove caps! macro

## [0.12.2](https://github.com/redbadger/crux/compare/crux_core-v0.12.1...crux_core-v0.12.2) - 2025-03-21

Patch release, no API changes.

- Fixes a bug in the command runtime, where it was possible, under certain circumstances, to cause a panic by polling a future that had already completed.

## [0.12.1](https://github.com/redbadger/crux/compare/crux_core-v0.12.0...crux_core-v0.12.1) - 2025-03-17

This is a maintenance release (minor non-breaking changes and dependency updates).

Note: For iOS shells, we have fixed a bug in the documentation that didn't account correctly for release builds.
You may need to update your build rules accordingly.
Please see the use of `${Configuration}` in the
[documentation](https://redbadger.github.io/crux/latest_master/getting_started/iOS/with_xcodegen.html#generate-the-xcode-project-for-our-ios-app).

### Other

- rust deps
- use SystemTime in crux_time API
- update doc for Core::new()
- add track_caller to test helpers

## [0.12.0](https://github.com/redbadger/crux/compare/crux_core-v0.11.3...crux_core-v0.12.0) - 2025-02-18

***Note this is a breaking change!***

The 3 bridge functions now return a Result instead of panicking.
The error type is [`BridgeError`](https://docs.rs/crux_core/latest/crux_core/bridge/enum.BridgeError.html),
which is a custom error type that can be used to
handle errors that occur with serialization and deserialization of messages,
as well as other errors that may occur during message processing.

All the [examples](https://github.com/redbadger/crux/tree/master/examples)
have been updated to use the new error handling as well as the recent `Command` API.

### Other

- Introduce error handling in the bridge
- Add tests for various ways of abusing the bridge
- Better error messages and testing to_string on BridgeError
- update testing page in book to reflect changes
- More readable resolve
- Fix up counter
- Update dependencies

## [0.11.3](https://github.com/redbadger/crux/compare/crux_core-v0.11.2...crux_core-v0.11.3) - 2025-02-03

This is an API compatible release.

Fixes a bug in `Command::and` that could cause a stack overflow when chaining many commands together.
see [#315](https://github.com/redbadger/crux/pull/315)

### Other

- Merge pull request [#311](https://github.com/redbadger/crux/pull/311) from redbadger/command-docs
- crux_core command docs
- crux_core readme

## [0.11.2](https://github.com/redbadger/crux/compare/crux_core-v0.11.1...crux_core-v0.11.2) - 2025-01-27

### Other

- Make the SSE capability in counter example universal (usable in sync and async context)  [#310](https://github.com/redbadger/crux/pull/310)
- add `#[must_use]` to `Command`
- Make CommandContext a public type
- add from/into helpers to Command

## [0.11.1](https://github.com/redbadger/crux/compare/crux_core-v0.11.0...crux_core-v0.11.1) - 2025-01-22

### Other

- Allow .map on Request and Stream builders
- update examples

## [0.11.0](https://github.com/redbadger/crux/compare/crux_core-v0.10.1...crux_core-v0.11.0) - 2025-01-21

_This release is a breaking change._

### Changes

The `App` trait has changed to support the new `Command` API. This will break every app,
but migration is straight-forward. Please see the
[Migration Guide](https://redbadger.github.io/crux/guide/effects.html#migrating-from-previous-versions-of-crux)


## [0.10.1](https://github.com/redbadger/crux/compare/crux_core-v0.10.0...crux_core-v0.10.1) - 2025-01-07

### Other

- [drop model to avoid deadlock](https://github.com/redbadger/crux/pull/287)

## [0.10.0](https://github.com/redbadger/crux/compare/crux_core-v0.9.1...crux_core-v0.10.0) - 2024-10-23

Several additional methods to help with testing Crux apps:

- Adds a `Clone` bound on  the `Operation` trait so that we can examine the operation and still resolve
  its owning request later on — this is a breaking change.
- Adds a `take_effects` method on `Update` to allow you to take effects off the Update that match the predicate
- Adds a `take_effects_partitioned_by` method on `Update` to allow you to take effects off the Update
  that match the predicate and also the remaining effects that don't match

## [0.9.1](https://github.com/redbadger/crux/compare/crux_core-v0.9.0...crux_core-v0.9.1) - 2024-10-21

- Fixes a memory leak that affects tasks that contain futures, see https://github.com/redbadger/crux/issues/268.
  This only affects tasks that contain futures, and only when the task is dropped before the future completes.

## [0.9.0](https://github.com/redbadger/crux/compare/crux_core-v0.8.1...crux_core-v0.9.0) - 2024-08-13

### Other
- merge 0.8.1 to master

## [0.8.1](https://github.com/redbadger/crux/compare/crux_core-v0.8.0...crux_core-v0.8.1) - 2024-08-12

### Bug fixes
- Fix a crash when dropping the core caused by the drop order interacting with async channels

## [0.8.0](https://github.com/redbadger/crux/compare/crux_core-v0.7.6...crux_core-v0.8.0) - 2024-05-21

Note: this is a breaking change release.

There are 2 main changes, both of which are breaking.

1. Simplify construction of capabilities, so they don't require the app type.
   The `Effect` derive macro no longer requires the name of the type that
   implements the `App` trait in situations where its name is not also `App`.
   This simplifies user code. See https://github.com/redbadger/crux/pull/241 for
   more details.

2. Requests now use `EffectId(u32)` instead of `Uuid`. This is the `id` that is
   used to identify the effect in the effect registry in order to match
   responses from the shell with their initial request. Ids are serialized as a
   plain integer of type `u32` and they can be reused as effects are resolved.
   See https://github.com/redbadger/crux/pull/238 for more details.

### Other

- update docs, comments and book
- Remove remaining mentions of the app attribute for Effect macro
- Make WithContext generic over Event, not App, enabling App types to be generic
- registry now slab allocated with u32
- add Clone impl for ComposeContext

## [0.7.6](https://github.com/redbadger/crux/compare/crux_core-v0.7.5...crux_core-v0.7.6) - 2024-05-15

### Other

- remove unused deps

## [0.7.5](https://github.com/redbadger/crux/compare/crux_core-v0.7.4...crux_core-v0.7.5) - 2024-05-14

This is a minor maintenance release, with the most interesting change being a
relaxation of the `Fn` trait bound to `FnOnce`/`FnMut` in capability event
callbacks. (see https://github.com/redbadger/crux/pull/229 for more info)

### Other

- deps
- remove Copy bound from map_event
- relax various func traits from Fn to FnOnce
- deps
- update all deps and dioxus examples
- typos
- Proof-read internals docs
- Convert bridges docs to anchors
- Convert runtime docs to anchors

## [0.7.4](https://github.com/redbadger/crux/compare/crux_core-v0.7.3...crux_core-v0.7.4) - 2024-03-24

### Other

- deps
- make http error a struct variant
- rust deps
- update counter example to new crux_http, WIP
- update examples to latest crux

## [0.7.3](https://github.com/redbadger/crux/compare/crux_core-v0.7.2...crux_core-v0.7.3) - 2024-02-02

### Changes

- Allow bring-your-own serializer/deserializer for the `Bridge`. This is not a
  breaking change as the existing bridge interface is the same. We have
  introduced a new `BridgeWithSerializer`, where you can plug in your own
  serialization format (e.g. JSON), but be aware that you'll have to provide
  your own serialization/deserialization shell-side code (in
  TypeScript/Swift/Kotlin).

- Re-exports `crux_macros` as `crux_core::macros` in order to help keep the
  version of macros in sync with the core. Prefer importing macros as
  `crux_core::macros`, rather than `crux_macros`

## [0.7.2](https://github.com/redbadger/crux/compare/crux_core-v0.7.1...crux_core-v0.7.2) - 2024-01-26

### Fixed

- fix clippy lints

### Other

- Introduce a Compose capability which allows composition of other capabilities
- Introduce `Never` type for capabilities that don't request effects
- Effect derive macro now allows skipping variants (to support `Never`
  operations)
- Make render capability is now Clone to support composition
- remove uuid unused wasm-bindgen feature flag

## [0.7.1](https://github.com/redbadger/crux/compare/crux_core-v0.7.0...crux_core-v0.7.1) - 2024-01-11

### Other

- update deps for Rust, Web, iOS and Android
- update examples to crux_core 0.7

## [0.7.0](https://github.com/redbadger/crux/compare/crux_core-v0.6.5...crux_core-v0.7.0) - 2023-12-03

### Fixed

- fix doc tests

### Other

- improve typegen error handling

## [0.6.5](https://github.com/redbadger/crux/compare/crux_core-v0.6.4...crux_core-v0.6.5) - 2023-11-29

### Other

- root deps
- rustfmt
- full error message

## [0.6.4](https://github.com/redbadger/crux/compare/crux_core-v0.6.3...crux_core-v0.6.4) - 2023-10-25

### Other

- update deps
- update leptos examples to remove Scope
- deps + tweaks
- avoid unnecessary coercion
- Remove existing generated java files before generating the new set
- deps
- deps
