# Type generation

## Why type generation?

Declaring every type across an FFI boundary is painful. Complex types
like nested enums, generics, and rich view models are awkward to expose
directly through general-purpose FFI binding tools. And even when you
_can_ declare them, maintaining the
declarations by hand as your app evolves is tedious and error-prone.

Crux sidesteps this problem by keeping the FFI surface as small as
possible. The entire core-shell interface is just three methods
(`update`, `resolve`, and `view`), and all data crosses the boundary as
serialized byte arrays (using [`bincode`](https://docs.rs/bincode)). The
shell doesn't need to know the Rust types at the FFI level at all.

BoltFFI gives Crux the bindings for that byte-oriented API, but it
doesn't remove the need for generated shell types. Two constraints
matter here:

- Shell types should be immutable value types. Rust-backed FFI objects
  can make ownership and mutation part of the UI boundary; immutability
  is still being worked through in
  [boltffi#292](https://github.com/boltffi/boltffi/issues/292).
- Shells need to connect view models to UI-native state mechanisms:
  Swift `@Observable`, Kotlin `StateFlow`, TypeScript framework state
  such as React `useState`, and C#
  `INotifyPropertyChanged`/`ObservableObject`. Those APIs expect native
  values or native observable wrappers, not Rust-backed objects.

Crux is still exploring where those responsibilities should sit, and
whether [`difficient`](https://github.com/redbadger/difficient/tree/main)
can reduce the payload over the wire by sending changes instead of
whole values. For now, type generation is the stable layer that gives
shells native value types while the FFI stays small.

That generated layer has a concrete job: the shell must serialize
events and deserialize effects and view models on its side of the
boundary. To do that, it needs equivalent type definitions in Swift,
Kotlin, TypeScript, or C#, along with the matching serialization code.
Type generation inspects your Rust types and generates those foreign
types and their `bincode` serialization implementations automatically.

## How it works

Type generation uses the [Facet](https://docs.rs/facet) crate for
zero-cost reflection. Types that derive the `Facet` trait can be
introspected at build time to discover their shape: fields, variants,
generic parameters. The
[facet-generate](https://github.com/redbadger/facet-generate) crate
uses that reflection data to generate equivalent types (and their
serialization code) in Swift, Kotlin, TypeScript, and C#.

The process has three parts:

1. **Annotate your types**: derive `Facet` on types that cross the
   FFI boundary, and use `#[effect(facet_typegen)]` on your `Effect`
   enum.
2. **Add a codegen binary to your shared crate**: a short `main`
   that registers your app and generates the foreign code.
3. **Run it**: typically via a `just typegen` recipe as part of your
   build workflow.

## Annotating your types

### Events, ViewModel, and other data types

Types that the shell needs to know about should derive `Facet` (along
with `Serialize` and `Deserialize` for the FFI serialization). Here's
the counter example:

```rust,no_run,noplayground
{{#include ../../../examples/counter/shared/src/app.rs:event}}
```

```rust,no_run,noplayground
{{#include ../../../examples/counter/shared/src/app.rs:view_model}}
```

Note the `#[repr(C)]` on the enum; this is required by Facet for
enums that cross the FFI boundary.

### The Effect type

The `Effect` enum uses the `#[effect(facet_typegen)]` attribute, which
tells the `#[effect]` macro to generate the type registration code
that the codegen binary needs:

```rust,no_run,noplayground
{{#include ../../../examples/counter/shared/src/app.rs:effect}}
```

The macro discovers the operation types carried by each variant (e.g.
`RenderOperation`) and registers them for type generation
automatically. It also records, per variant, the operation kind the
operation declares and the `Format` of its `Output`, which is the data
behind the [operation kinds and handler API](#operation-kinds-and-the-effect-handler-api)
below.

### Skipping and opaque types

Not all event variants need to cross the FFI boundary. Internal
events (ones the shell never sends) need two attributes, because serde's
derive and facet's derive each read only their own attributes:

```rust,no_run,noplayground
{{#include ../../../examples/counter-routing/shared/src/app.rs:event}}
```

In this example, `Set`, `Update`, and `UpdateBy` are internal events:
the shell never creates them, so each one has both attributes.

- `#[serde(skip)]` makes the bridge refuse the variant when it
  deserializes an event from the shell. It also means that the payload
  does not need to implement `Serialize` or `Deserialize`.
- `#[facet(skip)]` makes type generation leave the variant out of the
  generated shell types.

A skipped variant can go anywhere in the enum, before or after the
variants that cross the FFI. The generated code uses the same variant
indexes as serde on each side of the wire, so the order of the variants
does not matter.

However, `Facet` must still be derivable on the _entire_ type,
including skipped variants. If a skipped variant contains a field
whose type doesn't implement `Facet` (like `crux_http::Result<...>`),
you need to mark that field with `#[facet(opaque)]` so the derive
succeeds. That's why `Set` has both `#[facet(skip)]` on the variant
and `#[facet(opaque)]` on its field.

## The codegen binary

Each shared crate includes a small binary that drives the type
generation. Here's the one from the counter example:

```rust,no_run,noplayground
{{#include ../../../examples/counter/shared/src/bin/codegen.rs}}
```

The key steps are:

1. **`TypeRegistry::new().register_app::<Counter>()?`**: discovers
   all types reachable from your `App` implementation (events, effects,
   view model, and the operation types they reference). `register_app` is
   the one way to register an app and its effect. A `TypeRegistry` holds one
   app, so a second call returns an error. `build()` also returns an error if
   the registry holds an effect without an app, or more than one effect.
2. **`.build()?`**: produces a `CodeGenerator` with the full type
   graph.
3. **`.boltffi(BoltFfi::new()...)`**: tells type generation where
   `boltffi pack` puts the FFI bindings for each shell: the `Shared`
   Swift module, the Kotlin package the types are generated into, the
   `shared` npm package at `../pkg`, and the C# namespace the types are
   generated into. For each language named here, the generated package
   gains an `FfiBridge` over `CoreFfi` and `Core` gains a constructor
   that takes only an `EffectHandler`, so the shell writes no adapter of
   its own (see [Bridging to BoltFFI](#bridging-to-boltffi)).
4. **`Config::builder(name, &output_dir)`**: configures the output.
   The `name` parameter is the package/module name (e.g. `"App"` for
   Swift, `"com.crux.examples.counter"` for Kotlin, `"app"` for
   TypeScript, `"CounterApp.Shared"` for C#). For Swift, the
   `.platform(..)` calls give the generated package the deployment
   floor that the BoltFFI package it depends on requires.
5. **`.swift(&config)?`** / **`.kotlin(&config)?`** /
   **`.typescript(&config)?`** / **`.csharp(&config)?`**: generates
   the code, including the target-language serialization runtime for
   `bincode`.

BoltFFI binding generation is run separately by the shell build recipes with
`boltffi pack ...`. The codegen binary does not run BoltFFI or read its
output; `.boltffi(..)` only repeats the names BoltFFI was configured with
in `boltffi.toml`.

### Cargo.toml setup

The codegen binary needs a few additions to your `shared/Cargo.toml`.

Declare the binary, gated on a `codegen` feature:

```toml
{{#include ../../../examples/counter/shared/Cargo.toml:typegen_bin}}
```

Enable `facet_typegen` in `crux_core`:

```toml
{{#include ../../../examples/counter/shared/Cargo.toml:typegen}}
```

And add `facet` as a dependency, because all types that cross the FFI
boundary derive `Facet`:

```toml
{{#include ../../../examples/counter/shared/Cargo.toml:typegen_deps}}
```

## Running type generation

Type generation is typically run via [Just](https://just.systems/)
recipes. Each shell runs the codegen binary and writes the output into
a `generated/` directory inside itself. In the counter example, the
layout looks like this:

```text
examples/counter/
├── shared/            # the Crux core
├── apple/
│   └── generated/     # Swift package "App"
├── Android/
│   └── generated/     # Kotlin package "com.crux.examples.counter"
├── web-react-router/
│   └── generated/
│       └── types/     # TypeScript package "app"
└── ...
```

The package names are set in `codegen.rs` via the `Config::builder`
call (see the codegen binary above).

Each shell's `Justfile` has a `typegen` recipe. For example, the Apple
shell runs:

```sh
RUST_LOG=info cargo run \
    --package shared \
    --bin codegen \
    --features codegen,facet_typegen \
    -- \
        --language swift \
        --output-dir generated
```

The `--output-dir` is relative to the shell directory where the recipe
runs, so the generated code lands right where the shell project can
reference it. The TypeScript shells use `generated/types` to keep the
types separate from the wasm package (which lives in `generated/pkg`).

The `generated/` directories are gitignored and regenerated as part of
the build process. Each shell's `build` recipe depends on `typegen`, and
where the codegen is configured to bridge to BoltFFI, `typegen` in turn
depends on the `boltffi pack` recipe, because the generated package
refers to BoltFFI's.

## What gets generated

For each target language, the codegen produces:

- **Type definitions**: enums, structs, and their serialization code,
  matching the shape of your Rust types. For example, `Event`,
  `Effect`, `ViewModel`, and any operation types.
- **Serialization runtime**: Serde and `bincode` implementations in the
  target language, so the shell can serialize events and deserialize
  effects and view models.
- **Helper extensions**: like `Requests.swift`, which provides
  convenience methods for working with effect requests.
- **An operation-kind accessor, a typed effect handler API and a `Core`
  that drives the loop**: see the next sections.

For Swift, Kotlin, TypeScript, and C#, this typegen output sits beside the
BoltFFI-generated binding package for the byte-oriented core API.

For TypeScript, the output directory is an npm package. Type generation runs
`pnpm install` and `tsc --build` in it, so the package holds the TypeScript
sources, the compiled CommonJS modules and their declarations. The `exports`
map in its `package.json` lists the paths that a shell can import:

- the package itself, which resolves to the module that `Config::builder`
  names (`app.js` in the examples)
- `<package>/bincode` and `<package>/serde`, the serialization runtime
- `<package>/<module>` for each generated module, for example
  `shared_types/app` when the shell installs the package as `shared_types`

Before each run, type generation deletes the output of the run before, so a
file that it no longer writes does not stay in the shell build. Do not keep your
own files in these folders:

- **Swift**: `<package_name>` in the output directory
- **Kotlin**: the folder of the package, and `com/novi`
- **C#**: the folder of the package, and `Facet/Runtime`
- **TypeScript**: the whole output directory

For TypeScript, a wrong output directory could delete the files of your shell.
If the directory has files, but not the `package.json` of an earlier run, type
generation returns an error and doesn't delete anything. Choose a different
directory, or empty this one.

The `package.json` of the package has `typescript` as its dev dependency, with
the range `^7.0.2`. Type generation builds the package with this TypeScript
version. To use a different range, for example the range that your web shell
uses, call `CodeGenerator::typescript_version`:

```rust,ignore
let typegen = TypeRegistry::new()
    .register_app::<Counter>()?
    .build()?
    .typescript_version("^7.1.0");
```

## Capability types and namespaces

A namespace gives each type one home, so two types with the same name cannot
clash. Each namespace becomes one generated module. Namespaces matter when
more than one app or effect uses the same types, for example a capability that
several apps share. They also let two types with the same name generate, if
each type is in a different namespace. For a capability that only one app
uses, a namespace changes only the generated module that holds its types.

The types of each capability are in a namespace named after the crate that
defines them:

| Crate       | Types                                                                                      |
| ----------- | ------------------------------------------------------------------------------------------ |
| `crux_core` | `RenderOperation`                                                                          |
| `crux_http` | `HttpRequest`, `HttpResult`, `HttpResponse`, `HttpHeader` and `HttpError`                  |
| `crux_kv`   | the operations, such as `GetValue`, and their outputs, such as `ValueResult` and `Value`   |
| `crux_time` | the operations, such as `NotifyAfter`, and their outputs, such as `TimerId` and `Instant`  |

Type generation makes one module for each namespace. Your own types stay in
the module that `Config::builder` names. The generated `Effect`,
`EffectHandler` and `Core` refer to the capability types in their own
modules. A shell file that names a capability type must import its module:

| Language   | Module of `crux_http`                          | What a shell file adds                                  |
| ---------- | ---------------------------------------------- | ------------------------------------------------------- |
| Swift      | the target `CruxHttp` in the generated package | `import CruxHttp`                                       |
| Kotlin     | the package `<package>.crux_http`              | `import <package>.crux_http.HttpRequest`                |
| TypeScript | the file `crux_http.ts`                        | `import { HttpRequest } from "shared_types/crux_http";` |
| C#         | the namespace `<Namespace>.CruxHttp`           | `using <Namespace>.CruxHttp;`                           |

The other capabilities follow the same rule: `CruxCore`, `CruxKv` and
`CruxTime` in Swift and C#, and `crux_core`, `crux_kv` and `crux_time` in
Kotlin and TypeScript. In TypeScript, the helper functions of a type are in
the module of the type, for example `httpResultOk` in
`shared_types/crux_http` and `valueBytes` in `shared_types/crux_kv`.

Each capability type has one home, so effects in different namespaces can
carry the same operation. Type generation rejects a type that is in two
namespaces.

### Namespaces for a custom capability

A custom capability crate can put its types in a namespace of its own in the
same way. A namespace is necessary if effects in more than one namespace carry
the operations, for example if several apps share the capability. If only one
app uses the capability, you do not need a namespace.

Add `facet-generate-attrs` as a dependency of the crate. Then put the
attribute on each operation and on each output:

```rust,ignore
use facet::Facet;
use facet_generate_attrs as fg;

/// Ask for the coordinates of the device.
#[derive(Operation, Facet, Clone, Debug, Serialize, Deserialize)]
#[operation(request, output = LocationResult)]
#[facet(fg::namespace = "my_location")]
pub struct GetLocation;

#[derive(Facet, Clone, Debug, Serialize, Deserialize)]
#[repr(C)]
#[facet(fg::namespace = "my_location")]
pub enum LocationResult {
    Ok(Location),
    Err(LocationError),
}
```

Type generation adds an operation and its output separately, so each one
needs the attribute. The output does not get the namespace of its operation,
because several operations can share one output. A type inside them, such as
`Location`, gets the namespace of the type that holds it, unless it has its
own.

If a custom operation has no namespace, type generation puts the operation
and its output in the namespace of the effect that carries it. If effects in
two different namespaces carry the operation, type generation does not make a
copy in each namespace. It fails with an error that names the type and the
two namespaces. The message includes text such as this:

```text
`my_location::GetLocation` generates as "GetLocation" in two namespaces, "ROOT" and "Feature".
```

To fix the error, give the operation and its output a namespace of their own,
as in the example above.

### An event that holds the output of a custom capability

An `Event` can hold the output of a custom capability. If the output has no
namespace and the effect of the app has a namespace, the output can be in
two namespaces: the namespace of the effect and the namespace of `Event`.
Type generation then fails with an error that names the type and the two
namespaces. Use one of these fixes:

- Give the output a namespace of its own with
  `#[facet(fg::namespace = "...")]`, as in the example above.
- Put `Event` in the namespace of the effect.
- Put the same `#[facet(fg::namespace = "...")]` on the field of `Event`
  that holds the output.

The types of `crux_core`, `crux_http`, `crux_kv` and `crux_time` have their
own namespaces, so they do not cause this error.

### An effect in a namespace

An app can put its `Effect`, `Event`, `ViewModel` and operations in a
namespace, for example to keep them together in one module:

```rust,ignore
#[effect(facet_typegen)]
#[facet(fg::namespace = "Feature")]
pub enum Effect {
    Render(RenderOperation),
    Http(HttpRequest),
}
```

`Request` and `Requests` are always in the root module, and the module of a
namespace cannot refer to the root module. Thus type generation puts the
generated API in two modules:

| Module          | Generated API                                                                                      |
| --------------- | -------------------------------------------------------------------------------------------------- |
| `Feature`       | `OperationKind`, `EffectSink`, `EffectHandler` and `EffectDispatcher` with `dispatch(effect, id)`  |
| the root module | `Request`, `Requests`, `dispatch(request)`, `CoreBridge`, `Core` and `FfiBridge`                   |

A shell implements `Feature.EffectHandler` (in Swift) and constructs the
`Core` of the root module. For an effect in the root namespace, the two
modules are one module.

In Swift, a type cannot have the name of the module of the effect. The root
module refers to the effect as `Feature.Effect`, and a type `Feature` would
capture that name. Type generation rejects such a type with an error that
names it.

## Operation kinds and the effect handler API

A shell holding a `Request { id, effect }` has to know two things that
are not in the bytes: what type to answer with, and *how many times*.
Both are static properties of the operation each `Effect` variant
carries. An operation declares a
[operation kind](../part-2/capabilities.md#one-output-per-operation) (notify,
request or stream) and one `Output`, so type generation emits them.

Next to the generated `Effect`, you get:

- an `OperationKind` type and a per-variant accessor, which is `nil` /
  `null` / `undefined` for an operation that declares no kind;
- an `EffectHandler` protocol or interface with one method per variant:
  a notification's method returns nothing, a request's method returns
  the operation's `Output`, a stream's method takes an
  `EffectSink<Output>`, and the method for an operation that declares no
  kind is handed `(operation, requestId, resolve)` to resolve itself;
- an `EffectDispatcher(handler, resolve)` that calls the right method
  and resolves the request never, once, or once per sink item,
  serializing each output with the generated bincode serializers.

The `resolve` you hand the dispatcher is your own
`(requestId, bytes) -> ()` callback around the core's `resolve` FFI.

The dispatcher has two entry points. `dispatch(effect, id)` takes the
effect and the id of a request. `dispatch(request)` takes a whole
`Request` and calls `dispatch(effect, id)`. `Request` is always in the
root module, but the effect can be in a namespace (see
[An effect in a namespace](#an-effect-in-a-namespace)). Thus
`dispatch(request)` is in the module of `Request`: an extension in Swift,
an extension function in Kotlin and an extension method in C#.
TypeScript has no extension methods, so `dispatch` has an overload that
takes any value with the `id` and the `effect` of a request.

Each `EffectHandler` method carries the doc comment of its operation type. A
capability states its contract with the shell in that doc (for example, what
each value of the output means), so you read it where you implement the method.

Here is what that looks like for an effect with one variant of each
kind, plus a `Legacy` operation that declares nothing. The generated code
names each capability type through its module (see
[Capability types and namespaces](#capability-types-and-namespaces)).

**Swift**

```swift
public enum OperationKind: Hashable, Sendable { case notify, request, stream }

extension Effect {
    public var operationKind: OperationKind? { /* generated switch */ }
}

public struct EffectSink<Item>: Sendable {
    public func send(_ item: Item)
}

@available(macOS 10.15, iOS 13.0, tvOS 13.0, watchOS 6.0, *)
public protocol EffectHandler: Sendable {
    func render(_ operation: CruxCore.RenderOperation)
    func http(_ operation: CruxHttp.HttpRequest) async -> CruxHttp.HttpResult
    func subscribe(_ operation: Subscribe, into sink: EffectSink<Message>)
    func legacy(_ operation: LegacyOperation, requestId: UInt32,
                resolve: @escaping @Sendable ([UInt8]) -> Void)
}

@available(macOS 10.15, iOS 13.0, tvOS 13.0, watchOS 6.0, *)
extension EffectHandler {
    public func render(_ operation: CruxCore.RenderOperation) {}
}

@available(macOS 10.15, iOS 13.0, tvOS 13.0, watchOS 6.0, *)
public struct EffectDispatcher: Sendable {
    public init(handler: any EffectHandler,
                resolve: @escaping @Sendable (UInt32, [UInt8]) -> Void)
    public func dispatch(_ effect: Effect, id: UInt32)
}

// In the module of `Request`
@available(macOS 10.15, iOS 13.0, tvOS 13.0, watchOS 6.0, *)
extension EffectDispatcher {
    public func dispatch(_ request: Request)
}
```

**Kotlin**

```kotlin
enum class OperationKind { NOTIFY, REQUEST, STREAM }

val Effect.operationKind: OperationKind?

fun interface EffectSink<in T> { fun send(item: T) }

interface EffectHandler {
    fun render(operation: RenderOperation) {}
    suspend fun http(operation: HttpRequest): HttpResult
    fun subscribe(operation: Subscribe, sink: EffectSink<Message>)
    fun legacy(operation: LegacyOperation, requestId: UInt, resolve: (ByteArray) -> Unit)
}

class EffectDispatcher(handler: EffectHandler, resolve: (UInt, ByteArray) -> Unit) {
    suspend fun dispatch(effect: Effect, id: UInt)
}

// In the package of `Request`
suspend fun EffectDispatcher.dispatch(request: Request)
```

A file in another package that calls `dispatch(request)` imports the
extension function as `<package>.dispatch`.

`dispatch` is `suspend`, because a request's handler method may be. Give
each request its own coroutine if one of them can take a while (a timer,
for instance), so the rest are not held up behind it.

**TypeScript**

```typescript
export type OperationKind = "notify" | "request" | "stream";
export function effectOperationKind(effect: Effect): OperationKind | undefined;

export interface EffectSink<T> { send(item: T): void }

export interface EffectHandler {
    render?(operation: CruxCore.RenderOperation): void;
    http(operation: CruxHttp.HttpRequest): Promise<CruxHttp.HttpResult>;
    subscribe(operation: Subscribe, sink: EffectSink<Message>): void;
    legacy(operation: LegacyOperation, requestId: uint32,
           resolve: (bytes: Uint8Array) => void): void;
}

export class EffectDispatcher {
    constructor(handler: EffectHandler,
                resolve: (id: uint32, bytes: Uint8Array) => void);
    public dispatch(request: { readonly id: uint32; readonly effect: Effect }): void;
    public dispatch(effect: Effect, id: uint32): void;
}
```

The generated union already uses `kind` as its discriminant, so the
accessor is the free function `effectOperationKind(effect)` rather than a
property.

**C#**

```csharp
public enum OperationKind { Notify, Request, Stream }

// emitted inside the generated Effect record, which is not partial
public OperationKind? OperationKind { get; }

public interface IEffectSink<in T> { void Send(T item); }

public interface IEffectHandler
{
    void Render(CruxCore.RenderOperation operation) { }
    Task<CruxHttp.HttpResult> Http(CruxHttp.HttpRequest operation);
    void Subscribe(Subscribe operation, IEffectSink<Message> sink);
    void Legacy(LegacyOperation operation, uint requestId, Action<byte[]> resolve);
}

public sealed class EffectDispatcher
{
    public EffectDispatcher(IEffectHandler handler, Action<uint, byte[]> resolve);
    public void Dispatch(Effect effect, uint id);
}

// In the namespace of `Request`
public static class EffectDispatcherExtensions
{
    public static void Dispatch(this EffectDispatcher dispatcher, Request request);
}
```

### Effect groups

An app can put the variants of its effect into groups with
`#[typegen(group = "Name")]`. The attribute changes only the generated shell
code. A test or a preview can then replace one group with a fake and keep the
real handlers for the other groups.

```rust,no_run,noplayground
#[effect(facet_typegen)]
pub enum Effect {
    Render(RenderOperation),
    #[typegen(group = "Network")]
    Http(HttpRequest),
    #[typegen(group = "Store")]
    KvGet(GetValue),
    #[typegen(group = "Store")]
    KvSet(SetValue),
    GetLocation(GetLocation),
}
```

The group name must be in upper camel case. Variants with the same name are in
the same group. For this effect, type generation emits:

- a `NetworkHandler` and a `StoreHandler`, with the methods of their variants
  (`INetworkHandler` and `IStoreHandler` in C#)
- an `EffectHandler` that refines (Swift), extends (Kotlin, TypeScript) or
  inherits (C#) the group handlers, and declares `render` and the methods of
  the variants in no group (here `getLocation`)

The shell then has one handler type of its own. This type holds one handler
for each group, and it implements the methods of the variants in no group
itself. Each language forwards the methods of a group in its own way:

- **Swift:** the type conforms to the generated `GroupedEffectHandler`
  protocol. The protocol requires one property for each group, and its
  extension forwards each method of a group to that property.
- **Kotlin:** the type delegates each group interface to its handler with
  `by`. Type generation emits no other type for this.
- **TypeScript:** the generated `groupedEffectHandler` function makes the
  handler. It takes an object with one handler for each group, and an object
  with the methods of the variants in no group. The second object can also
  have `render`. If it has `render`, the handler forwards `render` to it. If
  not, `render` does nothing.
- **C#:** the type implements the generated `IGroupedEffectHandler`
  interface. The interface requires one property for each group, and has a
  default implementation of each method of a group. The generated `Core` calls
  the handler through `IEffectHandler`, so these implementations apply.

```swift
struct AppEffectHandler: GroupedEffectHandler {
    let network: any NetworkHandler
    let store: any StoreHandler

    func getLocation(_: GetLocation) async -> Location? { /* ... */ }
}

let handler = AppEffectHandler(network: OfflineNetwork(), store: InMemoryStore())
```

In Swift, the type of each property must be the protocol of its group
(`any NetworkHandler`), not the type of one handler.

```kotlin
class AppEffectHandler(
    network: NetworkHandler,
    store: StoreHandler,
) : EffectHandler, NetworkHandler by network, StoreHandler by store {
    override suspend fun getLocation(operation: GetLocation): Location? = TODO()
}
```

```typescript
const handler = groupedEffectHandler(
  { network: new OfflineNetwork(), store: new InMemoryStore() },
  { getLocation: () => Promise.resolve(london) },
);
```

```csharp
public sealed class AppEffectHandler : IGroupedEffectHandler
{
    public AppEffectHandler(INetworkHandler network, IStoreHandler store)
    {
        Network = network;
        Store = store;
    }

    public INetworkHandler Network { get; }
    public IStoreHandler Store { get; }

    public Task<Location?> GetLocation(GetLocation operation) =>
        throw new NotImplementedException();
}
```

If every variant except `Render` is in a group, the handler type has only the
group handlers. The second argument of `groupedEffectHandler` is then
optional, and it can have only `render`.

One type that implements all of `EffectHandler` still compiles, so you can add
groups and change the shell later. If no variant is in a group, type generation
emits one `EffectHandler` with all the methods, as described above. Type
generation rejects `Render` in a group. It also rejects a group whose handler
has the name of a shared type or a name of the generated API, for example
`group = "Effect"`.

Two more rules apply only when you generate one language:

- In C#, a group cannot have the name of a variant in no group, because the
  property of the group and the method of the variant would have the same name.
  A group can have the name of one of its own variants.
- In TypeScript, if the effect has groups, a shared type in the namespace of
  the effect cannot be called `Pick`, because `groupedEffectHandler` uses the
  utility type with that name.

### The generated Core

The dispatcher resolves each request, but the shell still needs a loop
around it. That loop is the same in every Crux app:

1. Serialize the `Event` and call the core's `update`.
2. Deserialize the `Requests` that come back.
3. If a request is `Render`, read the view again. Send every other
   request to the dispatcher.
4. When the dispatcher resolves a request, call the core's `resolve`
   and process the new requests that it returns.

Type generation knows every type in this loop, so it generates the
loop as a `Core` class. `Core` names `Request` and `Requests`, so it is in
the root module, with `Request`.

![The layers of a shell that uses the generated Core. The UI reads the view from Core and sends events to it. Core sends the serialized event through FfiBridge and the CoreFfi bindings from BoltFFI to the Rust core, and gets the requests back. Core handles Render itself and gives the other requests to the generated EffectDispatcher. The dispatcher calls the shell's own EffectHandler, and resolves each request through the bridge. A legend shows which boxes are generated.](./generated_core.svg)

`Core` talks to the Rust core through a `CoreBridge` protocol (Swift,
Kotlin, TypeScript) or `ICoreBridge` interface (C#) with three
byte-level methods. If BoltFFI generates your bindings, tell the codegen
where they are and type generation implements the protocol for you (see
[Bridging to BoltFFI](#bridging-to-boltffi) below), so a shell constructs
`Core` from nothing but its `EffectHandler`. Otherwise (another binding
generator, a test double, a preview), you implement it yourself around
whatever produces the bytes, and hand it to `Core` with your
`EffectHandler`:

```swift
public protocol CoreBridge: Sendable {
    func update(_ event: [UInt8]) -> [UInt8]
    func resolve(_ id: UInt32, _ output: [UInt8]) -> [UInt8]
    func view() -> [UInt8]
}

@available(macOS 14.0, iOS 17.0, tvOS 17.0, watchOS 10.0, *)
@Observable
@MainActor
public final class Core {
    public private(set) var view: ViewModel
    public init(bridge: any CoreBridge, handler: any EffectHandler)
    public convenience init(handler: any EffectHandler)   // with a BoltFFI config
    public func update(_ event: Event)
    public func process(_ requests: [Request])
    public func process(bytes: [UInt8])
}
```

```kotlin
interface CoreBridge {
    fun update(event: ByteArray): ByteArray
    fun resolve(id: UInt, output: ByteArray): ByteArray
    fun view(): ByteArray
}

class Core(bridge: CoreBridge, handler: EffectHandler, scope: CoroutineScope) {
    constructor(handler: EffectHandler, scope: CoroutineScope)   // with a BoltFFI config
    val view: StateFlow<ViewModel>
    fun update(event: Event)
    fun process(requests: List<Request>)
    fun process(bytes: ByteArray)
}
```

```typescript
export interface CoreBridge {
    update(event: Uint8Array): Uint8Array;
    resolve(id: uint32, output: Uint8Array): Uint8Array;
    view(): Uint8Array;
}

export class Core {
    view: ViewModel;
    constructor(bridge: CoreBridge, handler: EffectHandler,
                onView: (view: ViewModel) => void);
    static create(handler: EffectHandler,                 // with a BoltFFI config
                  onView: (view: ViewModel) => void): Promise<Core>;
    update(event: Event): void;
    process(requests: Request[]): void;
    processBytes(bytes: Uint8Array): void;
}
```

C# gets `ICoreBridge` and `sealed class Core(ICoreBridge, IEffectHandler)`,
which implements `INotifyPropertyChanged` and raises `PropertyChanged` for
its `View` property, with `Update(Event)`, `Process(IReadOnlyList<Request>)`
and `Process(byte[])`. With a BoltFFI config it also has a
`Core(IEffectHandler)` constructor.

Things worth knowing:

- **`Core` owns `Render`.** It recognizes the variant carrying
  `crux_core::render::RenderOperation`, re-reads the view from the bridge
  when one arrives, keeps it in `view`, and publishes it the way each
  platform expects: `view` is an `@Observable` property in Swift, a
  `StateFlow` in Kotlin, an `onView` callback in TypeScript, and a
  `PropertyChanged` event in C#. The initial view is read in the
  constructor without a notification. Because `Core` handles it, `EffectHandler.render`
  has a default that does nothing (a protocol extension in Swift, a
  default method in Kotlin and C#, an optional `render?` in TypeScript).
  Implement it only if you drive `EffectDispatcher` without `Core`.
- **The view is held, not just forwarded.** That is deliberate: it is
  where diff-based view updates will be applied when they arrive, without
  changing how you use `Core`.
- **`process(bytes)` is for middleware.** A Rust side that pushes
  effects to the shell asynchronously (the `CruxShell.process_effects`
  callback in the middleware examples) can hand those bytes straight to
  `Core`. It tolerates an empty byte array.
- **Concurrency.** The Swift `Core` is `@MainActor`; the dispatcher's
  resolve hops back to the main actor before touching the bridge. The
  Kotlin `Core` dispatches each request, and
  processes each resolution, in its own coroutine on the scope you pass.
  In C#, `PropertyChanged` may be raised on a thread-pool thread after
  an asynchronous request completes, so marshal to your UI thread in the
  handler.
- **No `Render`, no `Core`.** An effect enum without a `RenderOperation`
  variant has no view loop to own, so only the handler API is emitted
  for it.
- **Turning it off.** `CodeGenerator::without_core()` leaves the handler
  API in place; `without_effect_handlers()` turns off both, because
  `Core` depends on the dispatcher.

### Bridging to BoltFFI

Type generation does not read BoltFFI's output: the two generators are
independent, and the package, module and class names BoltFFI uses are
decisions you made in `boltffi.toml` and `ffi.rs`. Repeat them in the
codegen and type generation emits the bridge for you:

```rust,ignore
let typegen = TypeRegistry::new()
    .register_app::<Weather>()?
    .build()?
    .boltffi(
        BoltFfi::new()
            .swift("Shared")   // the Swift module; the package is at ../Shared
            .kotlin()          // CoreFfi is in the generated package
            .typescript("shared", PackageLocation::Path("../pkg".into()))
            .csharp(),         // CoreFfi is in the generated namespace
    );
```

Each language is opted in separately; one you do not name gets exactly
the output described above. `BoltFfi::class(..)` renames the exported
class if yours is not `CoreFfi`; `swift_package(..)`, `kotlin_package(..)`,
`typescript_package(..)` and `csharp_namespace(..)` cover bindings that
live somewhere other than the defaults.

For a named language the generated module gains an `FfiBridge`
(`CoreBridge` implemented over `CoreFfi`, bytes in and bytes out, with the
Swift `Data` conversion and the `@unchecked Sendable` declaration where
they belong), and `Core` gains a constructor that takes only the handler:

```swift
let core = Core(handler: WeatherHandler())
```

```kotlin
val core = Core(handler, CoroutineScope(SupervisorJob() + Dispatchers.Main.immediate))
```

```typescript
const core = await Core.create(new WeatherHandler(), setView);
```

```csharp
var core = new Core(new CounterHandler());
```

TypeScript's is an `async` factory because the wasm module loads
asynchronously: `Core.create` awaits the package's `initialized` promise
before touching `CoreFfi`, so the shell never calls into a module that
has not finished loading. `CoreBridge` and the two-argument constructors are
also emitted, so a preview or a test can hand `Core` a fake, and a shell
whose FFI has a different shape (the middleware examples, whose
`CoreFfi::new` takes a callback) still writes its own adapter.

Three consequences for the build:

- **Swift.** `FfiBridge.swift` imports the BoltFFI module, so the generated
  package depends on the BoltFFI package: `Package.swift` gains
  `.package(path: "../Shared")` and the target depends on its product. SPM
  requires a dependent package's deployment target to be at least its
  dependency's, and BoltFFI's package declares one, so give the generated
  package a `platforms:` floor to match through the `Config`:

  ```rust,ignore
  Config::builder("App", &out_dir)
      .platform(".iOS(.v16)")
      .platform(".macOS(.v13)")
      .build()
  ```

  Your app target does not need to link the BoltFFI package itself; it
  reaches it through the generated one.
- **TypeScript.** The generated `package.json` depends on the BoltFFI
  package (`"shared": "file:../pkg"`), and type generation runs
  `pnpm install` in the generated package, so run `boltffi pack wasm`
  *before* typegen, as the Android and web recipes in the examples do.
  `boltffi pack wasm` in turn needs the app's dependencies (see
  [React](../part-1/shell/web/react.md)), so the app depends on both
  generated packages with `link:`. `pnpm install` can then run before
  either package exists.

  The generated `package.json` also depends on `@boltffi/runtime`, at
  the exact version that Crux is tested with
  (`DEFAULT_BOLTFFI_RUNTIME_VERSION`). The package
  that `boltffi pack wasm` writes accepts any version of the runtime. A
  runtime with a different wasm ABI fails when the module loads, so the
  direct dependency makes `pnpm install` take the correct one. If your
  app links a different version of `boltffi`, set the same version with
  `BoltFfi::typescript_runtime("x.y.z")`.
- **C#.** `FfiBridge.cs` is compiled into the generated project, so that
  project needs the assembly `CoreFfi` lives in (the NuGet package
  `boltffi pack csharp` builds), even when both share a namespace. Name
  that package with `BoltFfi::csharp_package(id, version)`, and the
  generated `.csproj` references it. The counter's codegen does this:

  ```rust,ignore
  BoltFfi::new()
      .csharp()
      .csharp_package("CounterApp.Shared.Ffi", "0.1.0") // `package_id` in boltffi.toml
  ```

  If a `Directory.Build.props` already adds this reference, remove it
  from there. Run `boltffi pack csharp` before the generated project is
  restored, as the Windows recipes do.

Kotlin needs nothing else when the bindings share the generated package,
which is how the examples are configured.

Setting `boltffi(..)` when there is no `Core` to bridge (no registered
app, no `Render` variant, or `without_core()`) is reported as an error
rather than silently ignored.

### Resolve errors

The bridge encodes some key properties of the effect into each request
id (which variant of the `Effect` enum the request carries, and whether
the shell resolves it once or many times), so it can catch common
mistakes early. When the shell calls `resolve`, the bridge checks the
id before it deserializes the response, and reports a mismatch as a
`ResolveError` that says what the outstanding request expects and what
the id carries. The bridge's `BridgeError` wraps it, so the message
the shell sees starts with `could not process response:`.

The id is opaque to the shell, so resolve with it exactly as it
arrived. The examples below are for an app whose `Effect` enum is
`Http` followed by `Render`.

#### Resolving a notification

```text
Attempted to resolve a request that is not expected to be resolved.
```

This is `ResolveError::Never`. The request was a notification, such as
`Render`, whose operation kind is `Notify`, and the core does not wait
for a response to a notification. It usually means a hand-written
dispatcher resolves every effect it handles, whatever its kind. Check
the `OperationKind` accessor on the effect, and resolve a `Request`
once and a `Stream` once per item.

#### Resolving with an id for a different effect

```text
Request 1 expects `Http` (variant 0), but response id 0x01000001 carries `Render` (variant 1).
```

This is `ResolveError::WrongEffect`. The core has a request outstanding
under that sequence number, but it was issued for a different variant
of the `Effect` enum from the one the id names. Either the id was
altered on its way back to the core, or it was issued by an earlier
instance of the core and happens to share a sequence number with a
request the current one is waiting on. An effect whose `EffectFFI`
implementation is hand-written may not know its variant names, and
then the message numbers the variants instead of naming them.

#### Resolving with an id of a different kind

```text
Request 1 expects the Request kind, but response id 0x00800001 carries the Stream kind.
```

This is `ResolveError::WrongKind`. The outstanding request expects to
be resolved once and the id says it is a stream, or the other way
round. The effect matches, so the id was most likely altered on its way
back to the core, or it was issued by an earlier instance of the core.

#### Resolving with an effect variant the enum does not have

```text
`shared::Effect` has only 2 variants, but response id 0x09000001 carries variant 9.
```

This is `ResolveError::NoSuchEffect`. The id names a variant beyond the
end of the `Effect` enum, so this core cannot have issued it. It
typically comes from an id altered on its way back to the core, or from
one kept from a build of the core whose `Effect` enum had more
variants.

#### Resolving a request that has finished

```text
Request with id 1 not found.
```

This is `ResolveError::NotFound`, with the id in decimal. Nothing is
outstanding under that id: the request was resolved already (a
`Request` is resolved exactly once), or the id was never issued.
Sequence numbers are not reused when a request completes, so resolving
twice reports this rather than reaching an unrelated later request.

An effect enum can have at most 256 variants, and `#[effect]` rejects a
larger one.

### Notes and escape hatches

- The handler API is **optional**. A shell can instead match on `Effect`
  and call `resolve` by hand, which is what Crux's Rust shells do. The [Leptos shell](../part-2/shell/leptos.md) matches
  the enum directly, because in Rust the match is already as precise as
  a handler interface.
- The Swift protocol and dispatcher carry
  `@available(macOS 10.15, iOS 13.0, tvOS 13.0, watchOS 6.0, *)`,
  because `Task {}` needs those versions and the generated
  `Package.swift` declares no `platforms:`. A package that declares its
  own platforms conforms without repeating the annotation. The methods
  for notifications and streams are synchronous and not isolated to an
  actor, so a `@MainActor` type that conforms to `EffectHandler` needs
  them in a `nonisolated` extension (see the
  [iOS chapter](../part-2/shell/ios.md)). The generated `Core` is
  `@Observable`, so it alone carries
  `@available(macOS 14.0, iOS 17.0, tvOS 17.0, watchOS 10.0, *)` and the
  generated file imports `Observation`; a shell with an older deployment
  target keeps the handler API and dispatcher, which stay at the lower
  bar, and drives the loop itself. `CoreBridge` is `Sendable`; an adapter around BoltFFI's
  non-`Sendable` `CoreFfi` class declares itself `@unchecked Sendable`,
  which is sound because the Rust bridge guards its state with mutexes.
  The generated `FfiBridge` carries that declaration; write it yourself
  only on an adapter of your own.
- `OperationKind`, `EffectSink`, `EffectHandler` and `EffectDispatcher`
  (and their C# `I`-prefixed forms) are reserved names in the namespace of
  the effect. `Core`, `CoreBridge`, `ICoreBridge`, `FfiBridge` and the C#
  `EffectDispatcherExtensions` are reserved names in the root namespace.
  If one of your shared types has the name of a generated type, the
  function that generates the language (for example `swift`) returns an
  error and doesn't change the output of an earlier run. A name is
  reserved only in a language that uses it, and `FfiBridge` only if you
  configure `boltffi`. An effect variant called `OperationKind` is an
  error only when you generate C# or TypeScript.
- The generated Swift package needs Swift 6.0 (Xcode 16) or later, and it
  builds in the Swift 6 language mode. Your app can keep its own language
  mode. Each generated type is `Sendable`, so a type from an external
  package must be `Sendable` too.
- `CodeGenerator::without_core()` turns off `Core` and `CoreBridge`, and
  with them the BoltFFI bridge, which is an error to configure alongside
  it; `CodeGenerator::without_effect_handlers()` turns off those and the
  handler API too, leaving the types you registered and the
  operation-kind accessor, because a shell that dispatches by hand still
  has to know how many times to resolve.
- The generated Kotlin needs `kotlinx-coroutines-core` for the `StateFlow`
  and the coroutine launches in `Core`. Kotlin type generation writes no
  `build.gradle.kts`, so add the dependency to the Gradle module that
  compiles the generated sources.
- A shared type named after a standard library type shadows it in the
  generated module: an operation called `Set` hides `Set` in Swift, Kotlin
  and TypeScript, and every shell then has to alias one of them at the
  import. The bundled capabilities avoid this with verb+noun names such as
  `SetValue`, and your own operations are worth naming the same way.
- Facet type generation requires `facet_generate` 0.24. If your app depends on
  `facet_generate` directly, use the same version.
