# Changelog

All notable changes to this project will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.0.0/),
and this project adheres to
[Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [0.21.0-rc0](https://github.com/redbadger/crux/compare/crux_core-v0.20.0...crux_core-v0.21.0-rc0) - 2026-12-16

### 💥 Breaking Changes

- **The serde-based type generation is removed.** The `typegen` feature, the
  `crux_core::type_generation::serde` module and its `crux_core::typegen`
  alias, `Operation::register_types`, the `Export` derive and
  `#[effect(typegen)]` are all removed. So are the `serde-generate`,
  `serde-reflection` and `include_dir` dependencies and the bundled
  `typegen_extensions/` runtimes.

  Facet type generation (`facet_typegen`) became the documented path in 0.19,
  and now it is the only one. To change to it, enable `facet_typegen` in place
  of `typegen`, and derive `Facet` on the types that cross the bridge. Then
  write `#[effect(facet_typegen)]` on the effect enum, and generate from
  `TypeRegistry` and `CodeGenerator` as described in
  [Type generation](https://redbadger.github.io/crux/part-4/typegen.html). `#[effect(typegen)]` is now a compile
  error that tells you this, so a crate that still uses the old path cannot
  lose its generated types without notice.

  `Operation::register_types_facet` keeps its name. This change completes the
  last phase of the [type generation RFC](https://redbadger.github.io/crux/rfcs/typegen.html),
  which removes the legacy backend.

- **The types of each capability are in a namespace named after its crate.**
  `RenderOperation` is in the `crux_core` namespace. The operations and outputs
  of `crux_http`, `crux_kv` and `crux_time` are each in a namespace named after
  their crate. Type generation makes one module for each namespace, so a shell
  file that names a capability type must import the module of that type. These
  are the modules for `RenderOperation`:

  - Swift: the target `CruxCore`.
  - Kotlin: the package `<package>.crux_core`.
  - TypeScript: `shared_types/crux_core`.
  - C#: the namespace `<Namespace>.CruxCore`.

  Your own types stay in the module that `Config::builder` names. Each
  capability type now has one home, so effects in different namespaces can
  carry the same operation. See
  [Type generation](https://redbadger.github.io/crux/part-4/typegen.html)
  ([#714](https://github.com/redbadger/crux/pull/714)).

- **A `TypeRegistry` holds one app.** `TypeRegistry::register_app` now
  registers the bridge types `Request` and `Requests` for the effect of the
  app, and records that effect. `#[effect(facet_typegen)]` no longer registers
  `Request` and `Requests`. Register the app and its effect only with
  `register_app`. `TypeRegistry::build` returns an error in these cases:

  - The registry holds an effect but doesn't hold an app. For example, the codegen binary
    calls `Export::register_types` on the effect, but does not call
    `register_app`.
  - The registry holds more than one effect.

  A second call to `register_app` also returns an error. To generate the types
  of a second app, use a second `TypeRegistry`. `register_app` now requires
  `A::Effect: EffectFFI`, which `#[effect(facet_typegen)]` implements
  ([#719](https://github.com/redbadger/crux/pull/719)).

- **Some names are reserved for the generated shell API.**
  `TypeRegistry::build` returns an error if a shared type has one of these
  names:

  - In the namespace of the effect: `OperationKind`, `EffectHandler`,
    `IEffectHandler`, `EffectSink`, `IEffectSink` and `EffectDispatcher`.
  - In the root namespace: `Core`, `CoreBridge`, `ICoreBridge`, `FfiBridge` and
    `EffectDispatcherExtensions`.

  The build also returns an error if an effect variant generates the name
  `OperationKind` in a language. The check uses the name that each language
  emits. So `operation_kind` and `#[facet(rename = "operation_kind")]` are
  errors too, because C# spells both as the record `OperationKind`. Rename the
  type or the variant with `#[facet(rename = "...")]`
  ([#702](https://github.com/redbadger/crux/pull/702),
  [#706](https://github.com/redbadger/crux/pull/706),
  [#720](https://github.com/redbadger/crux/pull/720)).

- **`EffectId`'s field is private.** An FFI bridge that wraps the `u32` that
  its shell passes back writes `EffectId::from(id)` instead of `EffectId(id)`.
  You cannot read the number back. The id is opaque, and its only use is to
  give it back to the bridge. On the wire the id is still a plain `u32`.

- **`ResolveError` is now `#[non_exhaustive]`.** An exhaustive `match` on it
  needs a `_` arm. After this change, a new variant is not a breaking change.

- **If you resolve a notification through the bridge, the bridge now reports
  `ResolveError::Never`.** In 0.20 it reported `ResolveError::NotFound`. If a
  test or other code expects `NotFound` when it resolves a notification, change
  it to expect `Never`.

### 🚀 Features

- **Every request now says how many times it expects to be resolved.** The core
  always knew this. `notify_shell` builds a request that nothing answers,
  `request_from_shell` builds one that takes a single response, and
  `stream_from_shell` builds one that takes a sequence. Until now, there was no
  way to ask. The new `OperationKind` makes this explicit:

  ```rust
  pub enum OperationKind { Notify, Request, Stream }
  ```

  You can read it wherever you hold a request:

  ```rust
  // the typed lane
  let kind = handle.kind();                // OperationKind

  // inside effect middleware
  let kind = resolver.kind();              // OperationKind
  ```

  The middleware accessor fills a gap. The documentation of `EffectResolver`
  always said to call `resolve` once for a one-shot effect and many times for a
  streaming one, but it didn't give a way to tell which kind of effect you held.

- **Operations can declare their operation kind.** `Operation` gains a `KIND`
  associated constant. The new `crux_core::operation` module has the three
  marker traits that go with it:

  ```rust
  use crux_core::{OperationKind, capability::Operation, operation};

  impl Operation for Publish {
      type Output = ();
      const KIND: Option<OperationKind> = Some(OperationKind::Notify);
  }

  impl operation::Notify for Publish {}
  ```

  You can send an operation that declares a kind only with the constructor that
  matches it: `notify_shell` for `Notify`, `request_from_shell` for `Request`
  and `stream_from_shell` for `Stream`. The wrong constructor is a compile
  error:

  ```text
  error[E0080]: evaluation panicked: this operation does not declare
  OperationKind::Request; send it with notify_shell or stream_from_shell instead
  ```

  The check is a constant that the compiler evaluates after monomorphisation.
  So `cargo build`, `cargo test` and `cargo clippy --all-targets` report it,
  but `cargo check` does not.

  `RenderOperation` now declares `Notify`. Nothing else changes. `KIND`
  defaults to `None`, which means "the call site decides", so every existing
  `Operation` implementation continues to compile and to behave as it did.
  Nothing changes on the wire, and no generated shell code changes.

- **`#[derive(Operation)]` is re-exported as `crux_core::macros::Operation`.**
  It writes the `Operation` implementation, the `KIND` constant and the marker
  trait, so a capability author declares an operation in one place:

  ```rust
  use crux_core::macros::Operation;

  #[derive(Operation, Facet, Debug, Clone, Serialize, Deserialize)]
  #[operation(request, output = GetResult)]
  pub struct Get {
      pub key: String,
  }
  ```

  See the `crux_macros` changelog for the full description.

- **`CodeGenerator::effects` tells what type generation knows about each
  effect variant.** For each variant, it gives the operation kind that the
  operation declares and the type with which its request resolves.
  `TypeRegistry::register_app` records this data for the effect of the app:

  ```rust
  let generator = TypeRegistry::new().register_app::<App>()?.build()?;
  let variants = &generator.effects()[0].variants;
  // ident: "Get", kind: Some(OperationKind::Request), output: Some(TypeName("GetResult"))
  ```

- **Type generation emits the operation kinds and a typed effect handler API
  for each shell language.** Facet type generation (`facet_typegen`) adds these
  declarations next to the generated `Effect`, in Swift, Kotlin, TypeScript and
  C#. A shell implements `EffectHandler`, and `EffectDispatcher` resolves each
  request for it. So the shell doesn't call `resolve` at all, and it can't resolve
  a request the wrong number of times or with bytes of the wrong type.
  `EffectDispatcher` does not resolve a notification. It resolves a request
  once, with the value that the handler returns. It resolves a stream once for
  each item that the sink of the handler receives.

  Swift:

  ```swift
  public enum OperationKind: Hashable, Sendable { case notify, request, stream }

  extension Effect {
      public var operationKind: OperationKind? { /* ... */ }
  }

  public struct EffectSink<Item>: Sendable { public func send(_ item: Item) }

  public protocol EffectHandler: Sendable {
      func render(_ operation: CruxCore.RenderOperation)
      func http(_ operation: CruxHttp.HttpRequest) async -> CruxHttp.HttpResult
      func subscribe(_ operation: Subscribe, into sink: EffectSink<Message>)
  }

  public struct EffectDispatcher: Sendable {
      public init(handler: any EffectHandler,
                  resolve: @escaping @Sendable (UInt32, [UInt8]) -> Void)
      public func dispatch(_ effect: Effect, id: UInt32)
  }

  extension EffectDispatcher {
      public func dispatch(_ request: Request)
  }
  ```

  TypeScript:

  ```typescript
  export type OperationKind = "notify" | "request" | "stream";
  export function effectOperationKind(effect: Effect): OperationKind | undefined;

  export interface EffectHandler {
      render?(operation: CruxCore.RenderOperation): void;
      http(operation: CruxHttp.HttpRequest): Promise<CruxHttp.HttpResult>;
      subscribe(operation: Subscribe, sink: EffectSink<Message>): void;
  }

  export class EffectDispatcher {
      constructor(handler: EffectHandler,
                  resolve: (id: uint32, bytes: Uint8Array) => void);
      public dispatch(request: { readonly id: uint32; readonly effect: Effect }): void;
      public dispatch(effect: Effect, id: uint32): void;
  }
  ```

  Kotlin gets `enum class OperationKind`, a `val Effect.operationKind` extension
  property, `fun interface EffectSink<in T>`, an `EffectHandler` interface
  whose request methods are `suspend`, and
  `class EffectDispatcher(handler, resolve)` with `suspend fun dispatch(effect, id)`.
  C# gets `enum OperationKind`, an `OperationKind?` property on the `Effect`
  record, `IEffectSink<in T>`, `IEffectHandler` with `Task<T>` request methods,
  and `sealed class EffectDispatcher` with `Dispatch(effect, id)`.

  `OperationKind`, `EffectSink`, `EffectHandler` and `EffectDispatcher` are in
  the module of the effect. `dispatch(request)` is in the module of `Request`,
  which is the root module. It is an extension in Swift, an extension function
  in Kotlin and an extension method of the class `EffectDispatcherExtensions`
  in C#. In TypeScript, it is an overload of `dispatch`. A Kotlin file in a
  different package must import `<package>.dispatch`. A C# file must have a
  `using` directive for the namespace of `Request`.

  If an operation doesn't declare a kind, its handler method gets the request id and
  a `resolve` callback that takes raw bytes. So a shell can use the handler
  API before each capability that it uses declares its operation kinds.

  A shell that matches on `Effect` and calls `resolve` itself continues to
  work. To turn off the handler API, call
  `CodeGenerator::without_effect_handlers()`. Type generation emits
  `OperationKind` and the `operationKind` accessor in all cases, because a shell
  that dispatches effects itself must know how many times to resolve each
  effect.

  The plugins use the `after_type` plugin hook of `facet_generate`, which
  fires for every top-level type, and the helpers that it exposes for them.

- **Type generation also emits a shell-side `Core`.** Even with the handler API,
  every shell still wrote the same loop by hand. The loop serializes the
  `Event`, calls the core's `update` and deserializes the `Requests`. It
  re-reads the view on `Render` and dispatches the other requests. On each
  resolve, it calls the core's `resolve` and loops over what that returns.
  Beside `EffectHandler` and `EffectDispatcher`, every generated package now
  has a `CoreBridge` protocol or interface (`ICoreBridge` in C#) over bytes,
  with `update(event)`, `resolve(id, output)` and `view()`. It also has a
  `Core` that owns the loop. The shell writes an adapter of a few lines from
  BoltFFI's `CoreFfi` to `CoreBridge` (or a fake, for previews and tests) and
  an `EffectHandler` for the platform work, and doesn't need anything more.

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
  environment and reads `core.view`. Only the Swift `Core` requires iOS 17 /
  macOS 14. The handler API keeps its iOS 13 / macOS 10.15 minimum.

  - Kotlin gets `interface CoreBridge` and `class Core(bridge, handler, scope:
    CoroutineScope)`, which exposes `val view: StateFlow<ViewModel>`.
  - TypeScript gets `interface CoreBridge` and `class Core(bridge, handler, onView)`
    with `update`, `process(requests)` and `processBytes(bytes)`.
  - C# gets `ICoreBridge` and `sealed class Core(bridge, handler)`, with
    `Update` and two `Process` overloads. It implements
    `INotifyPropertyChanged` and raises `PropertyChanged` for `View`.

  `process(bytes)` is for the requests that middleware pushes to the shell
  asynchronously.

  `Core` handles `Render` itself (it re-reads the view, holds it and
  publishes it), so **`EffectHandler.render` now has a default that doesn't do anything**
  in all four languages. The default is a Swift protocol extension, a Kotlin or
  C# default method, or an optional member in TypeScript. Implement
  `render` only if you drive `EffectDispatcher` without `Core`. Type generation
  emits `Core` only when the effect enum has a
  `crux_core::render::RenderOperation` variant. `CodeGenerator::without_core()`
  turns off `Core` and keeps the handler API. `without_effect_handlers()` turns
  off both. The generated Kotlin needs `kotlinx-coroutines-core`, so add it to
  the Gradle module that compiles the generated code.

  `CoreBridge` and `Core` are in the module of `Request`, which is the root
  module. So if the effect is in a namespace, they are in a different module
  from the effect ([#720](https://github.com/redbadger/crux/pull/720)).

  `TypeRegistry::register_app` records the `Event` and `ViewModel` types of the
  app as an `AppMeta`. `CodeGenerator::app()` gives this `AppMeta`.
  `EffectVariantMeta` gains `render: bool`.

- **Type generation can bridge `Core` to BoltFFI's bindings itself.** If you
  tell the `CodeGenerator` where BoltFFI put its output, type generation also
  generates the adapter. A shell then constructs `Core` from only its
  `EffectHandler`:

  ```rust,ignore
  TypeRegistry::new().register_app::<App>()?.build()?.boltffi(
      BoltFfi::new()
          .swift("Shared")                                        // import Shared, ../Shared
          .kotlin()                                               // CoreFfi is in the generated package
          .typescript("shared", PackageLocation::Path("../pkg".into()))
          .csharp(),                                              // CoreFfi is in the generated namespace
  )
  ```

  You opt in each language separately. A language that you do not name does
  not change. For a named language, the module of `Core` gains `FfiBridge`.
  No other module gets it
  ([#610](https://github.com/redbadger/crux/pull/610)). `FfiBridge` is
  `CoreBridge` over `CoreFfi`, with the Swift `Data` conversion and
  `@unchecked Sendable` where they belong. `Core` gains `Core(handler:)` in
  Swift, `Core(handler, scope)` in Kotlin, `static async create(handler, onView)`
  in TypeScript (it awaits the `initialized` promise of the wasm module) and
  `Core(handler)` in C#. `BoltFfi::class(..)` renames the exported class.
  `swift_package(..)`, `kotlin_package(..)` and `csharp_namespace(..)` set
  layouts that are not the default. Type generation still emits `CoreBridge`
  and the two-argument constructors, for fakes and for FFI shapes that the
  bridge does not cover, such as `CoreFfi::new(shell)` in the middleware
  examples.

  The bridge has two consequences for the build. First, the generated Swift
  package now depends on BoltFFI's package (`.package(path: "../Shared")` and the
  product on its target). It needs a `platforms:` floor no lower than that
  package's floor. Set the floor with
  `Config::builder(..).platform(".iOS(.v16)")`, a new `Config` setting that
  works with or without the bridge. Your app target no longer has to link the
  BoltFFI package directly. Second, the generated TypeScript `package.json`
  depends on the wasm package, so run `boltffi pack wasm` before type generation.

  A `boltffi(..)` configuration that doesn't have a `Core` to bridge
  (`without_core()`, no registered app, or no `Render` variant) is an error.
  Type generation doesn't silently ignore it.

- **Each `EffectHandler` method carries the doc comment of its operation.**
  Type generation writes the doc of the operation type on its method in the
  generated `EffectHandler`, in Swift, Kotlin, TypeScript and C#. A capability
  states its contract with the shell in that doc, so the shell author reads
  it where they implement the method. `EffectBuilder::variant` reads the doc
  from the operation's `Shape`, so it now requires `Op: Facet`. Every
  operation that an effect carries already implements `Facet`.

- **The operations of an effect go into the namespace of the effect.** If an
  effect has its own `#[facet(fg::namespace = "...")]`, `#[effect(facet_typegen)]`
  registers its operations and their outputs in that namespace. An operation or
  output with its own namespace keeps it. The new
  `TypeRegistry::register_in_namespace_of` does this, and the macro calls it
  ([#711](https://github.com/redbadger/crux/pull/711)).

- **Request ids are structured, so a bad resolve tells you what is wrong.**
  An `EffectId` was a bare counter. Now the bridge encodes three things into
  each id: the effect variant that the request carries, whether the shell
  resolves it once or many times, and a sequence number. The bridge does not
  reuse the sequence number when the request completes. Id `0` is reserved.
  Every notification gets that one id, and the bridge doesn't store anything for it.
  The layout is private to the bridge and can change in any release. A shell
  resolves with the id exactly as it arrived.

  The bridge checks each id before it deserializes anything. `ResolveError`
  gains three variants to report what the bridge finds:

  ```text
  Attempted to resolve a request that is not expected to be resolved.  // id 0
  `shared::Effect` has only 2 variants, but response id 0x09000001 carries variant 9.
  Request 1 expects `Http` (variant 0), but response id 0x01000001 carries `Render` (variant 1).
  Request 1 expects the Request kind, but response id 0x00800001 carries the Stream kind.
  ```

  `WrongEffect` carries both sides as `EffectVariant { index, name }`, and
  `NoSuchEffect` names the effect type.

  `NotFound` now means only what it says: the id wasn't issued, or the
  request is already resolved.

  `EffectFFI` gains a defaulted `variant_index()` method, a `VARIANT_COUNT`
  constant and a `variant_name(index)` function. `#[effect]` overrides all
  three. A hand-written implementation continues to compile. Its ids carry
  variant index zero, and its errors give variant numbers instead of names.

- **`CodeGenerator::typescript_version` sets the TypeScript version of the
  generated package.** `CodeGenerator::typescript` writes `typescript` as the
  dev dependency in the `package.json` of the generated package. Then it builds
  the package with that TypeScript version. The new builder method sets the
  range, for example `.typescript_version("^7.1.0")`. The default range is
  `^7.0.2` (it was `^5.8.3`), which agrees with the web shells in the examples.
  The constant `DEFAULT_TYPESCRIPT_VERSION` holds the default range.

- **`CommandContext::try_spawn` spawns a task, or tells you that it cannot.**
  It returns `SpawnError::CommandDropped` if the command no longer exists.
  `CommandContext::spawn` panics in that case. `crux_core::command` now exports
  `SpawnError` and `JoinHandle`
  ([#576](https://github.com/redbadger/crux/pull/576)).

- **The docs state how long a command lives and what an abort cancels.** Each
  call to `App::update` starts a command with its own lifetime. An
  `AbortHandle` cancels the tasks of the command and the subcommands that it
  composes. If you abort a composed subcommand, its parent continues after the
  subcommand is cleaned up. If you abort the command that holds a `.then`, the
  next command of the `.then` does not start. `map_event` and `map_effect` keep
  the lifetime of the command that they map. An abort handle that you get
  before the map still controls the original command. `first.then(second)`
  starts `second` after `first` and the tasks that it owns finish. It does not
  wait for the app to process the events of `first`. Cancellation does not
  remove events that are already in the queue, and it does not stop work that
  the shell already started
  ([#576](https://github.com/redbadger/crux/pull/576)).

### 🐛 Bug Fixes

- **`crux_core::macros` is now available whenever the `crux_macros` feature is on.**
  The re-export depended on the `default` feature. A crate that set
  `default-features = false` and enabled `crux_macros` did not get the module
  ([#682](https://github.com/redbadger/crux/pull/682)).
- **An abort takes effect while the tasks of a command wait.** An abort, or a
  task spawned from outside the command, now wakes the command, so the
  executor sees the change at once. Before, the executor saw it only at the
  next poll of the command. A `JoinHandle` now wakes when its task is aborted
  or when the command that owns the task is dropped, also if the task waits. A
  `JoinHandle` no longer misses the end of a task that finishes while the
  handle registers. `JoinHandle::abort` doesn't do anything after the task finishes
  ([#576](https://github.com/redbadger/crux/pull/576)).
- **Two shared types that generate the same name are now an error.** Before,
  the type registry kept the type that it found first and silently dropped the
  other. For example, an app's own `ListKeys` beside `crux_kv`'s `ListKeys`
  gave a single generated `ListKeys`, and shells failed to compile far from
  the cause ([#601](https://github.com/redbadger/crux/issues/601)). Now
  `TypeRegistry` rejects the pair at registration. The error names both Rust
  types and the fix: rename one with `#[facet(rename = "...")]` or give it its
  own namespace. The check applies to types that you register directly, and
  to types that it finds through a field or variant. The check is in
  `facet_generate` ([redbadger/facet-generate#137](https://github.com/redbadger/facet-generate/pull/137)).
- **`CodeGenerator::typescript` fails when `pnpm install` or `tsc` fails.**
  Before, it ran both on the generated package but ignored their exit status,
  so only the shell's build found a module that did not type-check
  ([#602](https://github.com/redbadger/crux/issues/602)). Now it returns the
  new `TypeGenError::CommandFailed`, with the command and its exit status.
  It still prints their output, so `tsc`'s diagnostics appear above the
  error. If `pnpm install` fails, that is now an error too. If the generated
  `package.json` depends on a package that is not built yet, such as a BoltFFI
  wasm package, build that package first.
- **Node.js can resolve the generated TypeScript package.** The generated
  `package.json` now has `main`, `types` and an `exports` map. The map covers
  the package, `./bincode`, `./serde`, `./package.json` and each generated
  module, for example `shared_types/app`. Before each run,
  `CodeGenerator::typescript` deletes `node_modules`, `pnpm-lock.yaml` and
  `tsconfig.tsbuildinfo` in the output directory, so a lockfile from an earlier
  build cannot make a frozen `pnpm install` fail.
- **The generated TypeScript package now depends on `@boltffi/runtime` at an
  exact version.** The package that `boltffi pack wasm` writes accepts any
  version of the runtime, so `pnpm install` took the newest one. When
  `@boltffi/runtime` 0.33.0 was published, the wasm module of an app on
  `boltffi` 0.32.1 failed to load with "BoltFFI ABI version mismatch". If
  `BoltFfi` names a TypeScript package, type generation now adds
  `@boltffi/runtime` at `DEFAULT_BOLTFFI_RUNTIME_VERSION` (0.32.1). If your
  app links a different version of `boltffi`, set the same version with
  `BoltFfi::typescript_runtime`
  ([#740](https://github.com/redbadger/crux/pull/740)).
- **A type generation error now has one `type generation failed:` prefix and
  doesn't end with a type name.** `TypeRegistry::register_app` and the code of
  `#[effect]` wrapped an error that already had the prefix, so the prefix
  repeated. The message of `register_type` also ended with the name of the type
  again ([#739](https://github.com/redbadger/crux/issues/739),
  [#741](https://github.com/redbadger/crux/pull/741)).
- **Kotlin type generation no longer writes a `build.gradle.kts`** into the
  generated directory, and it removes a file that an earlier version wrote.
  Kotlin 2.4 tries to compile a `.kts` file in a source directory as a script,
  so that file broke shells that add the generated directory to `srcDirs`.
- **A type that only the generated shell API names is imported (Swift,
  TypeScript).** The effect dispatcher and `EffectHandler` name each
  operation's output, and `Core` names the app's event and view model. Before,
  one of those types could be in a namespace that nothing else in the app
  module used. Then the generated Swift didn't have an `import` or a target
  dependency for it, and the TypeScript didn't have an `import * as`, so
  neither built
  ([#614](https://github.com/redbadger/crux/issues/614)). The plugins now
  declare those types to `facet_generate`, which adds the import, and in Swift
  includes the dependency in its check for cycles between targets
  ([redbadger/facet-generate#173](https://github.com/redbadger/facet-generate/pull/173)).
- **The generated shell API builds in more cases.** These fixes apply to the
  effect handler API and `Core`, which are new in this release:

  - The generated code names the event, the view model and each output the
    way the emitter of each language does. Before, a C# `Core` could
    serialize an event in the root namespace as a class, and an output that is
    a unit enum in a different namespace did not build
    ([#603](https://github.com/redbadger/crux/issues/603),
    [#613](https://github.com/redbadger/crux/pull/613)).
  - The generated code declares each output format that the effect handler
    needs, for example the helpers for `Option<u64>`. Before, such an output
    did not build in Swift, Kotlin or TypeScript
    ([#728](https://github.com/redbadger/crux/pull/728)).
  - In Swift, a request with a unit output does not bind its output to a
    constant, so the compiler doesn't give a warning
    ([#655](https://github.com/redbadger/crux/issues/655),
    [#683](https://github.com/redbadger/crux/pull/683)).
  - The check for reserved names looks in the namespace of the effect, not
    only in the root namespace
    ([#701](https://github.com/redbadger/crux/issues/701),
    [#702](https://github.com/redbadger/crux/pull/702)).
  - If the effect is in a namespace, the code builds in all four languages
    ([#720](https://github.com/redbadger/crux/pull/720)).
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

- **Facet type generation now requires `facet_generate` 0.23.1.** Only the
  `facet_typegen` feature is affected.
- **`crux_core` depends on `facet-generate-attrs` 0.19.0** for the namespace
  attribute on `RenderOperation`. If your crate also depends on
  `facet-generate-attrs`, take it from the same source as `facet_generate`
  (both from crates.io, or both from the same git revision). If not, type
  generation cannot read the namespace attribute and fails with
  `bad attribute format`.
- **The crate docs describe BoltFFI 0.32.** Call `boltffi::scaffolding!()` once
  at the root of the crate, and put `#[boltffi::export]` on the `CoreFfi`
  struct as well as on its `impl` block
  ([#685](https://github.com/redbadger/crux/pull/685)).
- `crux_core` requires `crux_macros` 0.11, which carries `#[derive(Operation)]`.
- `crux_core` is released in lockstep with `crux_http` 0.21, `crux_kv` 0.15
  and `crux_time` 0.19. `crux_kv` and `crux_time` deprecate their enum APIs in
  favour of the per-operation types. See their changelogs and the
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
- remove Copy ound from map_event
- relax vaious func traits from Fn to FnOnce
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
