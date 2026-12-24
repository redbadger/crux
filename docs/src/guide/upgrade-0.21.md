# Upgrading from 0.20 to 0.21

This is a checklist to move an app from `crux_core` 0.20 to 0.21. Do the steps
in order: first the dependencies, then what stops your app compiling, then
what to check when you regenerate your shells. Everything after that is
optional.

The largest change, operations as types, has its own
[migration guide](./migrate-per-operation-types.md). You don't have to do it
to upgrade: the enum APIs of `crux_kv` and `crux_time` are deprecated, but they
still work.

---

## 1. Update your dependencies

Each capability crate is built against one `crux_core` minor version, so move
them all together:

| Crate | 0.20 | 0.21 |
| --- | --- | --- |
| `crux_core` | 0.20.0 | 0.21.0 |
| `crux_http` | 0.20.0 | 0.21.0 |
| `crux_kv` | 0.14.0 | 0.15.0 |
| `crux_time` | 0.18.0 | 0.19.0 |
| `crux_macros` | 0.10.1 | 0.11.0 |

`crux_core` re-exports the macros of `crux_macros`, so you need `crux_macros`
only if you depend on it directly.

```toml
# Cargo.toml
[dependencies]
crux_core = "0.21"
crux_http = "0.21"
crux_kv = "0.15"
crux_time = "0.19"
```

```admonish note title="Release candidates"
Until 0.21.0 is released, a release candidate needs an exact pin, because a
caret requirement doesn't select a pre-release. For rc0, use these pins:

- `crux_core = "=0.21.0-rc0"`
- `crux_http = "=0.21.0-rc0"`
- `crux_kv = "=0.15.0-rc0"`
- `crux_time = "=0.19.0-rc0"`
- `crux_macros = "=0.11.0-rc0"`
```

Then check the pins around them:

- [ ] **`facet`** stays at `=0.46.5`.
- [ ] **`facet_generate`**: `crux_core`'s `facet_typegen` feature now uses
      0.23.1 (it was 0.19). Change it only if your own crate depends on
      `facet_generate`.
- [ ] **`facet-generate-attrs`** moves from 0.18 to 0.19.0. If your own crate
      depends on it, take it from the same source as `facet_generate` (both
      from crates.io, or both from the same git revision). If not, type
      generation cannot read a `#[facet(fg::namespace = "...")]` attribute and
      fails with `bad attribute format`.
- [ ] **BoltFFI** moves from 0.29.3 to 0.32.1. Move all three pieces at once:
      the `boltffi` crate (`boltffi = "=0.32.1"`), the CLI
      (`cargo install boltffi_cli --version '=0.32.1' --locked`) and
      `@boltffi/runtime` 0.32.1 in each web shell's `package.json`. `crux_core`
      doesn't depend on BoltFFI, so Cargo won't catch a mismatch for you, and a
      runtime that doesn't match the crates breaks the web shells. BoltFFI 0.32
      also needs `boltffi::scaffolding!()` once at the root of the crate, and
      `#[boltffi::export]` on the `CoreFfi` struct as well as on its `impl`
      block.

---

## 2. Fix what no longer compiles

### The serde-based type generation is gone

Facet type generation became the documented path in 0.19, and now it is the
only one.

- [ ] Replace the `typegen` feature with `facet_typegen`. Do this on
      `crux_core`, on `crux_macros` if you depend on it directly, and on each
      capability crate where you enable it (`crux_http`, `crux_kv`,
      `crux_time`).
- [ ] Replace `#[effect(typegen)]` with `#[effect(facet_typegen)]`. The old form
      is now a compile error that tells you so.
- [ ] Remove any `#[derive(Export)]`, and any use of `crux_core::typegen`,
      `crux_core::type_generation::serde` or `Operation::register_types`.
      `Operation::register_types_facet` keeps its name.
- [ ] Derive `Facet` on the types that cross the bridge, and generate from a
      codegen binary using `TypeRegistry`. [Type generation](../part-4/typegen.md)
      covers [the annotations](../part-4/typegen.md#annotating-your-types),
      [skipped and opaque types](../part-4/typegen.md#skipping-and-opaque-types)
      and [the codegen binary](../part-4/typegen.md#the-codegen-binary).

### `ResolveError` has grown

- [ ] `ResolveError` is now `#[non_exhaustive]`, so an exhaustive `match` on it
      needs a `_` arm.
- [ ] If you resolve a notification through the bridge, it now fails with
      `ResolveError::Never`. In 0.20 the bridge reported `NotFound`, so update
      any test that expects that error. `NotFound` now means only an id that
      wasn't issued, or a request that is already resolved.
- [ ] Three new variants, `NoSuchEffect`, `WrongEffect` and `WrongKind`, report
      an id that doesn't belong to the request it claims to answer.

### `HttpError` has a new variant

A request header value can contain only visible ASCII, space and horizontal tab.
A request with any other value now fails with `HttpError::InvalidHeaderValue`,
and isn't sent to the shell. In 0.20, the header was dropped without an error, or
the header builder panicked.

- [ ] If you have an exhaustive `match` on `HttpError`, add an arm for
      `InvalidHeaderValue`. Do this in your shells too, after you regenerate the
      types.
- [ ] If a header value comes from data (a file name or a user's name, for
      example), encode it before you set the header.
- [ ] If you match on the error from `Config::add_header`, change
      `HttpError::Io` to `HttpError::InvalidHeaderValue`.

### Request ids are no longer a counter

In 0.20 an id was a counter that went up by one for every request. It now
carries the effect variant, the operation kind and a sequence, and every
notification shares id 0.

- [ ] If a shell or a test makes up an id, or expects ids to be `0`, `1`, `2`…,
      change it to use the id that arrived with the request. There's nothing in
      the id for a shell to read. See [resolve errors](../part-4/typegen.md#resolve-errors).
- [ ] The field of `EffectId` is now private. If a hand-written FFI bridge
      wraps the id that its shell passes back, change `EffectId(id)` to
      `EffectId::from(id)`.

### An effect enum has at most 256 variants

- [ ] `#[effect]` rejects an enum with more, because the variant index takes
      eight bits of the request id. It's a compile error, so you'll know.

### `Render` and HTTP only go through their own `Command` constructor

`RenderOperation` now declares itself a notification and `HttpRequest` a
request.

- [ ] If you send either with a different constructor (`request_from_shell`
      for a render, say), that is now a build error. `cargo build`,
      `cargo test` and `cargo clippy --all-targets` report it, but
      `cargo check` does not. Your own operations aren't affected unless you
      give them a kind.

### Deprecation warnings

- [ ] The enum APIs of `crux_kv` (`KeyValue`, `KeyValueOperation`, …) and
      `crux_time` (`Time`, `TimeRequest`, …) are deprecated. If you build with
      warnings as errors, either migrate (see the
      [migration guide](./migrate-per-operation-types.md)) or put
      `#[allow(deprecated)]` on the code that uses them for now. The
      [deprecations table](./migrate-per-operation-types.md#deprecations) names
      each replacement.

---

## 3. Regenerate your shells, and check them

Type generation now emits more than your types: an operation-kind accessor on
each effect, an `EffectHandler` and `EffectDispatcher`, and, when your effect
enum has a `Render` variant, a `Core` and a `CoreBridge`. A shell that matches
on `Effect` and calls `resolve` by hand continues to work. A few things can still
trip you up:

- [ ] **Capability types have their own modules.** The types of `crux_core`
      (`RenderOperation`), `crux_http`, `crux_kv` and `crux_time` are each in
      a namespace named after their crate, so type generation puts them in a
      module of their own. Import that module in each shell file that names
      one of these types: for example `import CruxHttp` in Swift,
      `<package>.crux_http` in Kotlin, `shared_types/crux_http` in TypeScript
      and `<Namespace>.CruxHttp` in C#. See
      [capability types and namespaces](../part-4/typegen.md#capability-types-and-namespaces).
- [ ] **One app for each `TypeRegistry`.** In your codegen binary, register
      the app and its effect only with `register_app`. If the binary calls
      `register_app` once and registers nothing else for the effect, it
      doesn't need to change. `#[effect(facet_typegen)]` no longer registers
      `Request` and `Requests`, and `register_app` registers them for the
      effect of the app. These cases now return an error:
  - A second call to `register_app`. To generate the types of a second app,
    use a second `TypeRegistry`.
  - An effect without an app, for example from a call to
    `Export::register_types` on the effect. `TypeRegistry::build` returns this
    error. Call `register_app` instead.
  - More than one effect in the registry. `TypeRegistry::build` returns this
    error too.

  `register_app` now also requires the effect to implement `EffectFFI`.
  `#[effect(facet_typegen)]` implements it for you.
- [ ] **Reserved names.** A shared type called `OperationKind`,
      `EffectHandler`, `IEffectHandler`, `EffectSink`, `IEffectSink` or
      `EffectDispatcher` in the namespace of the effect, or `Core`,
      `CoreBridge`, `ICoreBridge`, `FfiBridge` or `EffectDispatcherExtensions`
      in the root namespace, or an effect variant called `OperationKind`, is
      now an error from `TypeRegistry::build`. Rename it with
      `#[facet(rename = "...")]`.
- [ ] **Two types with the same generated name** are now an error. 0.20 kept
      the first and silently dropped the other. Rename one, or give it a
      namespace of its own.
- [ ] **A `Core` of your own.** The generated package now has a class called
      `Core`. On Android, a hand-written `Core` in the same Kotlin package is a
      real clash, because the two share a fully-qualified name. D8 fails release
      builds with "Type … Core is defined multiple times". Debug builds put both
      in the APK and crash on launch. In Swift and TypeScript, your `Core`
      shadows the generated one or sits beside it, and the build does not
      break. But a rename is still clearer. Rename yours (the tutorial uses
      `CoreWrapper`), or turn the generated one off with
      `CodeGenerator::without_core()`.
- [ ] **Kotlin.** The generated code needs `kotlinx-coroutines-core`. Add it
      to the Gradle module that compiles the generated sources. Type
      generation no longer writes a `build.gradle.kts` into the generated
      directory, and it removes the file that an earlier version wrote.
- [ ] **TypeScript.** `CodeGenerator::typescript` now fails if `pnpm install`
      or `tsc` fails in the generated package. Before, it continued, so a
      generated package that doesn't type-check now fails during type
      generation instead of in your shell's build.

---

## 4. Adopt what's new

None of this is required, but it removes most of the code a shell writes.

- [ ] **Per-operation types.** Move to `crux_kv::store::KeyValue`,
      `crux_time::clock::Time` and one effect variant per operation, and use
      `#[derive(Operation)]` for your own capabilities. The
      [migration guide](./migrate-per-operation-types.md) walks through it,
      and [Building capabilities](../part-2/capabilities.md) explains the
      design.
- [ ] **The generated `Core`.** Implement the generated `EffectHandler` and let
      `Core` run the loop your shell used to write by hand. See
      [who drives the loop](../part-2/shell.md#who-drives-the-loop) and
      [the generated Core](../part-4/typegen.md#the-generated-core).
- [ ] **The generated BoltFFI bridge.** Add `.boltffi(BoltFfi::new()...)` to
      your codegen binary, and `Core` gets a constructor that takes only your
      handler. See [bridging to BoltFFI](../part-4/typegen.md#bridging-to-boltffi).
      Two build changes come with it:
  - TypeScript: the generated `package.json` now depends on the wasm
    package, and type generation runs `pnpm install`, so run
    `boltffi pack wasm` **before** type generation.
  - Swift: the generated package depends on BoltFFI's, so give it a
    `platforms:` floor with `Config::builder(..).platform(".iOS(.v16)")`.
- [ ] **The operation kind in middleware.** `resolver.kind()` tells effect
      middleware whether it holds a notification, a request or a stream. See
      [Middleware](../part-3/middleware.md).
- [ ] **HTTP from your own operations.** If you have an operation of your own
      that the shell answers with `HttpResult`, `crux_http` can now turn it
      into the same `Response` or `HttpError` a `crux_http` request gives you.
      See [Handling crux_http rejections](./http-rejections.md#your-own-operations-that-answer-with-httpresult).

---

## 5. Know the rules for commands

The way commands run is the same as in 0.20, so you don't have to change
anything here. But the docs now state the rules for sequencing and
cancellation, so you can rely on them:

- `first.then(second)` starts `second` after `first` and the tasks that it
  owns finish. It doesn't wait for the app to process the events that `first`
  sends.
- An `AbortHandle` cancels the tasks of its command and the subcommands that
  the command composes. It doesn't cancel a command that a later call to
  `update` returns.
- If you abort a composed subcommand, its parent continues. If you abort the
  command that holds a `.then`, the next command of the `.then` doesn't start.
- `map_event` and `map_effect` keep the lifetime of the command that they map.
  An abort handle that you get before the map still controls the original
  command.
- An abort doesn't remove events that are already in the queue, and it doesn't
  stop work that the shell already started.

[Cancelling commands](../part-2/effects.md#cancelling-commands) explains these
rules. One small API addition comes with them: `CommandContext::try_spawn`
returns `SpawnError::CommandDropped` if the command no longer exists, where
`spawn` panics.

---

The [one trait per operation kind RFC](https://github.com/redbadger/crux/pull/629)
proposes further changes to how operations are declared, for a later release.
Nothing in it applies to 0.21.
