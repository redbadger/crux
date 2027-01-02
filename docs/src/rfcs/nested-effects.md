# RFC: Nesting a Crux app in a host app

```admonish
This RFC is **proposed**. It builds on the
[per-operation types RFC](./per-operation-types.md), the
[generated `Core` RFC](./generated-core.md), the
[capability contracts RFC](./documented-effect-handlers.md), and the crate
namespaces for capability types
([#710](https://github.com/redbadger/crux/issues/710)).
```

This RFC proposes a way to nest a standalone Crux app inside the core of a
host app. A team can then write an app once (for example, an account
manager), test it as an ordinary app, and put it inside each app of a suite.
The nested app is a "package": a full `App`, with its own events, model,
view model, `Effect`, operations and tests. The same `App` runs standalone
with its own `Core`, or inside a host, with no change.

The mechanism is a new marker, `#[effect(nested(app = ...))]`. With it, a
variant of an `#[effect]` enum holds the effect enum of the package, and the
host names the namespace of the package's types. The host adds one variant to
its `Effect`, and type generation gives the shell one handler for the host and
one for the package. The package is a plain Crux app, with no type generation
attributes.

## Summary

A host marks the variant with `#[effect(nested(app = ...))]`:

```rust
#[effect(facet_typegen)]
pub enum Effect {
    Render(RenderOperation),
    Http(HttpRequest),
    #[effect(nested(app = crux_account::App))]
    Account(crux_account::Effect),
}
```

The macro gives the host a `From<crux_account::Effect>`, an FFI variant that
holds the child's FFI enum, and request ids that count the child's variants
after the host's own. The namespace of the child's types is `Account`, the
name of the variant. Type generation registers the child's types in that
namespace, and generates a handler API for each effect in its own module. The host's `EffectHandler` gets an `account` member of the child's
handler type, and the host's dispatcher passes each child effect to the
child's dispatcher.

The RFC also gives a direction for two open typegen issues. For
[#712](https://github.com/redbadger/crux/issues/712), one `TypeRegistry`
holds one app: `register_app` registers `Request` and `Requests` for the root
effect only. [#719](https://github.com/redbadger/crux/pull/719) made this change on its own. For
[#713](https://github.com/redbadger/crux/issues/713), each namespace that has
an effect declares its own `OperationKind`. Nested effects need both changes.

A spike on this branch shows that the Rust side and the Swift side of the
design work for one host and one child. It also shows two levels of nesting,
over the bridge and for the render in Swift. It runs the same child `App`
standalone. The spike builds on [#719](https://github.com/redbadger/crux/pull/719), which keeps one app in a
registry, and on [#720](https://github.com/redbadger/crux/pull/720), which puts `Core` beside `Request`. Both are on
`master`. It also uses `RegistryBuilder::pin_type_in`
([facet-generate#456](https://github.com/redbadger/facet-generate/pull/456)),
which is in facet_generate 0.23.2.
The spike rejects a nested effect in Kotlin, TypeScript and C#. The sections
below say what the spike covers and what it does not.

## Why?

### Most apps need modules, not packages

Most apps that grow past one screen split into modules: the nested state
machines of the weather example, or several features over one model. One
`App` and one `Effect` already serve these apps well, and the feature types
can go in namespaces of their own. This RFC does not change modules, and
modules are not its target.

### A packaged app has no good home today

Some teams want to write a feature once and include it in each app of a
suite. An account manager is a typical example. It has its own events, model,
view, operations and tests, and it runs inside the host core. Thus it has all
the parts of an app, but today it has no concrete `Effect` of its own.

Today the package exports a free `update` function, which must be generic
over the host's `Effect`, with a bound for
each operation that it uses:

```rust
pub trait AccountEffect:
    From<Request<HttpRequest>> + From<Request<GetToken>> + Send + 'static
{
}

pub fn update<Eff: AccountEffect>(event: Event, model: &mut Model) -> Command<Eff, Event> {
    // ...
}
```

This works, but it has costs:

- The host lists each operation of the package as a flat variant of its own
  `Effect`. When the package adds an operation, every host must add a
  variant.
- The host and the package share one variant for each operation type. If the
  package wants its own `Http` handling (for example, with a different base
  URL or credentials), the shell cannot tell the two apart.
- The package has no concrete `Effect` of its own. To test itself or to run
  standalone, it needs an effect of its own that copies the bound. The shell
  handler for that effect is not the handler that a host uses. Thus the shell
  handles the package's operations once for the standalone app and again for
  each host.
- Type generation sees one flat effect, so the shell handler of the package
  is mixed into the handler of each host.

### Two cores side by side are a different design

Issues #712 and #713 came from a test with two apps in one `TypeRegistry`, as
if a shell ran two `Core` values. That design gives the package its own
bridge, its own requests and its own generated `Core`. The users who ask for
packages want the package to run inside the host core, so that the host can
send it events and hold its model. Thus this RFC treats side-by-side cores as
a non-goal and uses the two issues as input for nested effects. A package
that runs standalone (see
[A package that runs standalone](#a-package-that-runs-standalone)) is not a
side-by-side core, because it is the only app in its shell and in its
registry.

## Goals

- Let a package be a full `App` that runs standalone with its own `Core`, or
  inside a host, with no change to the package.
- Let a host include the `Effect` of a packaged app as one variant, with no
  list of the package's operations.
- Let the host and the package each have a variant for the same operation
  type (for example, both have `Http`), and keep them apart over the bridge
  and in the shell.
- Keep the request id format and the bridge as they are.
- Let the package test itself as an ordinary app, and let the host test the
  package's effects through the host.
- Generate a handler API for the package in its own module, so that a shell
  implements the package's handler once and gives it to each host. The same
  module serves the package when it runs standalone.
- Leave the generated code of existing apps unchanged. The dispatcher entry
  point `dispatch(_ effect: Effect, id: UInt32)` that each app gets came with
  [#720](https://github.com/redbadger/crux/pull/720) (see
  [A package that runs standalone](#a-package-that-runs-standalone)).

## Non-goals

- Modules in one app. They already work with one `Effect`.
- Side-by-side cores: two `Core` values, with two bridges, in one shell.
- Shipping the shell side of a package's handler with the package. This RFC
  makes it possible later (see [Next steps](#next-steps)).
- Sharing one copy of the generated capability types between packages that
  are built separately. That is a separate point of #710.

## Design

### A packaged app is a full `App`

The proposal is that a package is a full `impl App`. The same `App` type runs
standalone with its own `Core`, or inside a host. All four associated types
nest in the host:

- `Event`: the host has a variant `Account(account::Event)`, and lifts the
  package's commands with `map_event(Event::Account)`.
- `Model`: the host model has a field of type `account::Model`.
- `ViewModel`: the host view model has a field of type `account::ViewModel`,
  which the package's `view` fills.
- `Effect`: the host has a variant `Account(account::Effect)` with
  `#[effect(nested(app = account::App))]`, and lifts the package's commands with
  `map_effect(Effect::Account)`.

The host keeps the package's `App` value as a field, and gives it its events
and its model:

```rust
#[derive(Default)]
pub struct App {
    account: account::App,
}

impl crux_core::App for App {
    // `Event`, `Model`, `ViewModel` and `Effect` hold the package's types.

    fn update(&self, event: Event, model: &mut Model) -> Command<Effect, Event> {
        match event {
            Event::Account(event) => self
                .account
                .update(event, &mut model.account)
                .map_event(Event::Account)
                .map_effect(Effect::Account),
        }
    }

    fn view(&self, model: &Model) -> ViewModel {
        ViewModel {
            account: self.account.view(&model.account),
        }
    }
}
```

The `&self` of `App` gives the package a place for its configuration. A full
`App` is optional. A package that exports only an `update` function also
works, with the same lift.

Events need no new machinery. An event goes one way, from the shell to the
core, as one serialized value. It has no request id, no handler and no
dispatch. The events that the package's commands send are wrapped in Rust by
`map_event`, and do not cross the FFI. From the shell, a package event is a
nested value of the host event, for example `.account(.signIn)` in Swift.

If a standalone shell sends startup events to the package, the host must
forward them when the package is nested.

### How the host learns what the package did

A host often must act on an outcome of the package. In the example, the host
loads a count when a user signs in, and clears the count when the user signs
out. The proposal is that a package reports its outcomes with output events.
The Elm community calls this pattern OutMsg, or the translator pattern. It is
a convention for apps, which the book chapter documents (see
[Next steps](#next-steps) item 7). It needs no change to `crux_core` and no
macro support.

The package declares its output events in an enum of their own, and its
`Event` holds that enum in an `Output` variant. The other events that the
shell never sends are in an `InternalEvent` enum, which an `Internal` variant
holds. The package marks both variants with `#[serde(skip)]` and
`#[facet(skip)]`, so these events do not cross the FFI and type generation
does not emit them. The package also marks each field with
`#[facet(opaque)]`, so the two enums need no `Facet` or serde derives:

```rust
pub enum Event {
    SignIn,
    SignOut,
    // ...

    #[serde(skip)]
    #[facet(skip)]
    Internal(#[facet(opaque)] InternalEvent),
    #[serde(skip)]
    #[facet(skip)]
    Output(#[facet(opaque)] OutputEvent),
}

pub enum InternalEvent {
    UserLoaded(DataResult),
    UserStored(DataResult),
}

// Output events for a host.
pub enum OutputEvent {
    SignedIn(String),
    SignedOut,
}
```

The package sends an output event with `Command::event` when the outcome
occurs. The account package sends `SignedIn` after a sign in, and also after
it loads a saved user at start. Thus a cold start and a new sign in look the
same to the host. The host translates the output events in the closure that
it gives to `map_event`:

```rust
self.account
    .update(event, &mut model.account)
    .map_event(|event| match event {
        account::Event::Output(output) => Event::Internal(match output {
            account::OutputEvent::SignedIn(user) => InternalEvent::UserChanged(Some(user)),
            account::OutputEvent::SignedOut => InternalEvent::UserChanged(None),
        }),
        event => Event::Account(event),
    })
    .map_effect(Effect::Account)
```

The inner `match` has an arm for each output event and no catch-all. If an
output event is added to the package, the host does not compile until the event
is handled.

`UserChanged` is an event of the host, which the shell never sends. The host
keeps the facts that it needs, for example the signed-in user, in its own
model. The package model needs no public accessor for the host.

The convention has these tradeoffs:

- The outcome comes back one step later. The output event goes through the
  event stream of the command, so the host handles it in a later call to
  `update`, not in the call that changed the package model.
- A package must ignore its own output events, because they come back to it
  when it runs standalone. If a host does not match `Output` at all, the output
  events go back to the package, which ignores them. Nothing reports an
  error. The output events are checked by the compiler only in a host that
  matches `Output`.
- The package `Event` mixes inputs and outputs. The serde and facet
  attributes keep the `Output` variant out of the shell API, but in Rust it
  is in the same enum as the events that the shell sends.

Sugar for this convention, for example a derive that splits the input events
of a package from its output events, is out of scope for this RFC.

### The Rust surface

A host marks a variant that holds a child effect with `#[effect(nested)]`.
The macro needs the marker, because it reads only the tokens of the enum. A
path such as `account::Effect` looks the same as a path to an operation type,
and the type can come from another crate, so the macro cannot find out which
one it is.

The marker has these forms:

| Form | What it does |
| --- | --- |
| `nested(app = A)` | The variant must hold `<A as App>::Effect`. Type generation puts the child effect, `<A as App>::Event` and `<A as App>::ViewModel` in a namespace with the name of the variant. |
| `nested(app = A, namespace = "N")` | The same, in the namespace `N`. |
| `nested` | Type generation puts only the child effect in a namespace with the name of the variant. |
| `nested(namespace = "N")` | The same, in the namespace `N`. |

The proposal is `nested(app = A)` for a packaged app. With `app`, the macro
checks at compile time that the variant holds `<A as App>::Effect`, and the
child needs no type generation attributes. The bare form is for a child that
is not a full `App`. The host (with attributes on its fields) or the child
then puts its `Event` and `ViewModel` in the namespace.

For a nested variant, the macro generates these items:

- The variant holds the child effect, not a `Request<Op>`.
- `From<account::Effect>` for the host `Effect`. The macro does not generate
  `From<Request<Op>>` for the child's operations. Thus the host and the child
  can both have a variant for `HttpRequest`.
- `is_account()`, `into_account()` and `expect_account()`, which give the
  child effect.

The host lifts the child's commands with the existing `Command` API, as in
the example above. `Effect::Account` and `Effect::from` give the same result under this
proposal. The Rust render lift under
[Alternatives considered](#lift-the-render-in-rust) makes them different.

An enum with no nested variant expands as it does on `master`. [#719](https://github.com/redbadger/crux/pull/719)
moved the registration of `Request` and `Requests` from the macro to
`register_app` (see [Type generation](#type-generation)).

### The FFI enum and the wire format

The FFI variant holds the FFI enum of the child:
`Account(<account::Effect as EffectFFI>::Ffi)`. The host's `serialize`
calls the child's `serialize` and wraps the result in the host variant.
Thus a child request goes over the bridge as a nested enum in the existing
`Request { id, effect }`, for example
`EffectFfi::Account(account::EffectFfi::GetToken(GetToken))`. The bridge does
not change.

### Request ids

The bridge puts the variant index of an effect in the top 8 bits of the
request id, and uses the index only to name the effect in an error. With
nested effects, the index is flat. Each variant of the host takes one index,
and each nested effect takes as many indices as its `VARIANT_COUNT`, in
declaration order. For the host above, the indices are:

| Index | Variant |
| --- | --- |
| 0 | `Render` |
| 1 | `Http` |
| 2 | `Account` → `Http` |
| 3 | `Account` → `GetToken` |
| 4 | `Account` → `Render` |

`VARIANT_COUNT` is the sum of the host's own variants and the counts of its
children. The macro cannot know a child's count, so it writes the count as a
constant expression and adds a constant assertion that the total is 256 or
less. The same rule works for a child that has children of its own.

A resolve that comes back still finds its request by id, so the bridge needs
no change to continue the child's command. An error such as `WrongEffect` or
`NoSuchEffect` gives the flat index and the variant name. For a nested effect,
`variant_name` gives the path of the variants that hold the request, such as
`Account.Http`. A host `Http` and a child `Http` thus have different names in
an error.

`Effect::name` gives the same path. A runtime observer gets this name as the
label of an effect, so the label shows which app made the request.

The macro does not know the names of the child's variants. Each effect thus has
a constant list of its names, `Effect::NAMES`, and the host joins its variant
name to each name of the child at compile time. The path stays a
`&'static str`, and nothing is allocated. If a child effect has a hand-written
`Effect` implementation with no `NAMES`, its requests have the name of the
host's variant only.

### Testing

A package tests itself as an ordinary app, with its own `EffectTestExt` and
its own `Core`. A host test that lifts the package's command gets the child effect from
`expect_account()` or `expect_only_account()`, and then uses the child's
helpers on it:

```rust
let mut request = cmd.expect_only_account().expect_get_token();
request.resolve("secret".to_string()).unwrap();
```

There is no `resolve_account`, because the child effect is not a request.

A host test cannot make a package model in a given state, because the fields
of the model are private. In the example in [#718](https://github.com/redbadger/crux/pull/718), the host
tests send events to the package through a helper. A host test can also send
a translated output event, for example
`Event::Internal(InternalEvent::UserChanged(None))`, to the host directly.

### Render in a nested effect

A packaged app has its own view state, so it uses `render()`. The child's
`Render` must reach the generated `Core`, which re-reads the host's view.

The proposal is to lift the render in the shell, not in Rust. The child's
render crosses the FFI as `Account(Render)`. Type generation records which
nested variants carry a render, at every level of nesting. The generated
`Core` treats `.account(.render)` the same as the host's `.render`: it
re-reads the view and does not call the dispatcher. Today the `Core` plugin
emits a `Core` only for a root effect that has a render variant. With this
proposal, it also emits one when only a nested effect has a render variant.

This design has these properties:

- It works with any `map_effect`. A host cannot lose a render by the choice of
  `Effect::Account` or `Effect::from`.
- It needs no new trait, no type check at run time, and no change to the
  expansion of existing effect enums.
- A Rust shell (Leptos, Yew or Dioxus) matches the nested render itself, for
  example `Effect::Account(account::Effect::Render(_))`.

The proposal is the shell lift, not the Rust lift (see
[Alternatives considered](#lift-the-render-in-rust)).

The spike on this branch builds the shell lift for Swift. The effect metadata
already records the registry name of the child effect for each nested variant.
`EffectMeta::render_paths` follows these names through the nested effects at
any depth, and gives each path to a render variant as a list of variant names
(for example `["Account", "Render"]`). The Swift `Core` plugin emits a `Core`
if the root effect or a nested effect has a render variant. In
`Core.process`, each path becomes a Swift pattern, and a request that matches
one re-reads the view and does not go to the dispatcher, as the root render
does today. For a host with a `Render` variant and a nested `Account` effect
that has one, the generated code is:

```swift
public func process(_ requests: [Request]) {
    for request in requests {
        switch request.effect {
        case .render, .account(.render):
            view = try! ViewModel.bincodeDeserialize(input: bridge.view())
            continue
        default:
            break
        }
        dispatcher.dispatch(request)
    }
}
```

With only one render pattern, `Core` keeps the `if case .render =
request.effect` form, so the output of an app with no nested effect does not
change. A host with no render variant of its own gets
`if case .account(.render) = request.effect`. A render that reaches the
dispatcher (for example, if a shell calls `EffectDispatcher` directly) goes to
the child handler's default `render`, which does nothing.

In the spike, a path holds the Rust identifiers of the variants, not their
registry names, so a renamed variant on the path is not supported. The Kotlin,
TypeScript and C# `Core` handle only the render variant of the root effect,
and the spike rejects a nested effect in these languages (see
[The shell API](#the-shell-api)). The `boltffi` check of each language follows
the same rule as its `Core` plugin. Thus, in Kotlin, a host with no render
variant of its own gets no `Core`, and `boltffi` gives an error.

### Type generation

**The child's types.** The host's `Export` calls the child's `Export`. The
child registers its operations, its FFI enum and its effect metadata in its
own namespace. An operation with no namespace of its own goes into the
child's namespace, as an operation of a namespaced effect does today.

**The host names the namespace.** The plugins emit the handler API once in
each namespace, so a nested effect needs a namespace of its own. With
`#[effect(nested(app = account::App))]`, the namespace is `Account`, the name
of the variant. `nested(app = account::App, namespace = "Auth")` gives it
another name. The child is a plain Crux app, with no namespace attribute. If a
type of the child has its own `#[facet(fg::namespace = "...")]`, the namespace
of the variant must agree with it, or type generation gives an error.

**The macro pins the child's types.** With `app = A`, the macro pins the FFI
enum of the child effect, `<A as App>::Event` and `<A as App>::ViewModel` to
the namespace. A bare `#[effect(nested)]` pins only the FFI enum of the child
effect. The types that a pinned type refers to, and that have no namespace of
their own, go in the same namespace. If the `Event` or the `ViewModel` is a
collection, such as `Vec<Item>`, the pin goes to each struct or enum in it. A
type with nothing to pin, such as `()`, needs no pin, and the macro leaves it.

The macro also implements a new method of `Export`, `pin_types`. It pins the
types of each nested app and then calls `pin_types` of the child, so it
covers every nested app at every depth. `register_app` calls `pin_types`
before it registers anything. Thus the order of registration does not
matter. An operation of the host, or of an earlier nested app, can refer to
a type of a nested app at any depth, with no attribute on that type.

**Why a pin.** facet_generate requires that every path that reaches a type
gives the same namespace. The effect macro can register the child's `Event` in
`Account`. But the host's own `Event` holds it in a field with no attribute,
and that says ROOT, so type generation gives a `TwoNamespaces` error. The macro
cannot add attributes to the host's `Event` and `ViewModel`, because it sees
only the effect enum. It can emit registration code, and a pin is
registration code.

A pin is a new API of facet_generate,
`RegistryBuilder::pin_type_in` ([facet-generate#456](https://github.com/redbadger/facet-generate/pull/456)).
It acts as a type-level `fg::namespace` that the caller applies. A pin must
agree with the type's own attribute, if it has one, or the pin gives an
error. facet_generate 0.23.2 has this API.

**Limits and errors.** The design has these limits:

- A type with no namespace that both the host and the child use is reached in
  two namespaces, and type generation gives a `TwoNamespaces` error, for
  example `generates as "Shared" in two namespaces, "ROOT" and "Child"`. To
  fix it, give the type an `fg::namespace` of its own.
- One child app nested under two different namespace names gives an error,
  because the two pins of its types do not agree. The message says to give
  both variants the same `namespace` argument.
- A type of the child with its own `fg::namespace` that does not agree with
  the namespace of the variant gives an error. The message says to use
  `namespace = "..."` with the namespace of the type, or to remove the
  attribute from the type.
- Two nested apps whose `Event` or `ViewModel` is a collection of one shared
  struct pin that struct to two namespaces, which gives an error. The message
  says to make the `Event` or the `ViewModel` a struct that holds the
  collection, and to give the shared struct an `fg::namespace` of its own.
- A type of a nested app that the shared crate registers with
  `register_type` before `register_app` is already in another namespace when
  the pin comes, and the pin gives an error. The message says to call
  `register_app` first, or to give the type an `fg::namespace` of its own.
- Two effects in one namespace give the error "a nested effect needs its own
  namespace". An example is two nested variants that have the same
  `namespace` argument. The message says to give each one a different
  namespace.
- A grandchild gets a flat namespace from its own variant name. In a host
  that holds `Account`, which holds `Profile`, the namespace of the grandchild
  is `Profile`, not `Account.Profile`.

**`Request` and `Requests` belong to the root effect (#712).** Today the
macro registers `Request<EffectFfi>` and `Requests<EffectFfi>` for each
effect. facet_generate makes one generated type for each generic type, so a
registry can hold only one `Request<_>`. A nested effect has no requests of
its own, because its requests go over the bridge inside the host's requests.
Thus the macro stops the registration, and `register_app` registers
`Request` and `Requests` for the effect of the app. This gives the answer to
#712: one registry holds one app. [#719](https://github.com/redbadger/crux/pull/719) made this change, and
`build()` rejects a second effect. The spike relaxes that check: a
registry can also hold the effects that the root effect nests, at any depth,
but not a second effect that is not nested.

**The root effect comes first.** The plugins treat the first effect in the
registry as the primary one. The child records its metadata before the host
does, so `build()` moves the root effect to the front.

**`OperationKind` in each namespace (#713).** The `operationKind` accessor
of each effect refers to `OperationKind`. Today only the module of the
primary effect declares it. The proposal is to declare `OperationKind` once
in each namespace that has an effect. The host's accessor converts the
child's `OperationKind` to its own, case by case:

```swift
case .account(let effect):
    switch effect.operationKind {
    case .notify?: return .notify
    case .request?: return .request
    case .stream?: return .stream
    case nil: return nil
    }
```

The output of an app with effects in one namespace does not change.

### The shell API

The handler plugin generates `EffectHandler` and `EffectDispatcher` for each
effect, in the module of that effect. The host's handler has a member of the
child's handler type, and the host's dispatcher passes each child effect to
the child's dispatcher, with the same `resolve`. Request ids are global, so
`resolve` needs no change.

In Swift, the host module gets this code:

```swift
public protocol EffectHandler: Sendable {
    func render(_ operation: CruxCore.RenderOperation)
    func http(_ operation: CruxHttp.HttpRequest) async -> CruxHttp.HttpResult
    var account: any Account.EffectHandler { get }
}

// In the proposed `EffectDispatcher.dispatch(_ effect: Effect, id: UInt32)`:
case .account(let effect):
    Account.EffectDispatcher(handler: handler.account, resolve: resolve).dispatch(effect, id: id)
```

Since [#720](https://github.com/redbadger/crux/pull/720), the dispatcher of each effect has the entry point
`dispatch(_ effect: Effect, id: UInt32)`, and `dispatch(_ request: Request)`
goes in an extension that calls it (see
[A package that runs standalone](#a-package-that-runs-standalone)). The
spike adds the `case .account` arm to the host's entry point.

The `Account` module gets its own `OperationKind`, `EffectHandler` and
`EffectDispatcher`, and the dispatcher has the entry point
`dispatch(_ effect: Effect, id: UInt32)`. This is the same API that the
package has when it runs standalone (see
[A package that runs standalone](#a-package-that-runs-standalone)). The child's `EffectHandler` gets
the default `render` that does nothing, as the host's does. Swift permits the
same type names in two modules. A shell module that imports both modules must
qualify the names that both declare: `EffectHandler`, `EffectDispatcher`,
`EffectSink`, `OperationKind` and `Effect`. In the example, the shell also
qualifies `Event` and `ViewModel`, because both modules declare them too. A
shell implements both protocols:

```swift
import App
import Account

struct AccountHandler: Account.EffectHandler {
    func http(_ operation: CruxHttp.HttpRequest) async -> CruxHttp.HttpResult { ... }
    func getToken(_ operation: Account.GetToken) async -> String { ... }
}

struct HostHandler: App.EffectHandler {
    let account: any Account.EffectHandler = AccountHandler()
    func http(_ operation: CruxHttp.HttpRequest) async -> CruxHttp.HttpResult { ... }
}
```

The example composes its handlers with the same one line,
`let account: any Account.EffectHandler = AccountHandler()`. The generated
Swift package exports only the `App` product. The shell imports `Account` and
`CruxKv` through transitive module visibility, as the existing examples do for
`CruxHttp`.

`Core` stays in the module of `Request`, which is the host module for a host
in ROOT. It does not change, except for the nested render.

The proposal is that Kotlin, TypeScript and C# get the same structure, with
each language's spelling of modules. The spike does not build this. Their
handler plugins would treat a nested variant as an operation, so type
generation for these languages rejects a nested effect with the error "nested
effects are not supported in Kotlin yet" (or TypeScript, or C#).

### A package that runs standalone

A package has no namespace attribute, so it is a regular app when it runs
standalone. Its types, `Request`, `Requests`, `Core` and `CoreBridge` are all
in ROOT, as for any app. The same `App` is the root app of a standalone shell
and the child of a host.

A Swift shell that shares views between the hosted and the standalone package
can name the generated Swift package of the standalone build `Account`. The
types are then `Account.ViewModel` and `Account.Event` in both builds, and the
views need no change.

A package that annotates its own types with `fg::namespace` has a root effect
in a namespace when it runs standalone. Any root effect in a namespace has this
case, and it is not specific to nested effects. Before [#720](https://github.com/redbadger/crux/pull/720), the handler plugin
and the `Core` plugin emitted `dispatch(_ request: Request)`, `CoreBridge` and
`Core` in the module of the root effect (`Account`). That module could not see
`Request` in ROOT, and `swift build` gave "cannot find type 'Request' in
scope". [#720](https://github.com/redbadger/crux/pull/720) has the fix, with a test for a root effect in a
namespace in all four languages. It changed where the plugins emit these
items:

- The handler plugin always emits `dispatch(_ effect: Effect, id: UInt32)` in
  the module of the effect.
- The plugins emit `dispatch(_ request: Request)` as an extension of the
  dispatcher, and also `CoreBridge` and `Core`, in the module of `Request`
  (ROOT).

For a root effect in ROOT, the two modules are one module. The output of such
an app still changes, because its dispatcher gets the new entry point
`dispatch(_ effect: Effect, id: UInt32)`, and `dispatch(_ request: Request)`
moves into an extension. A shell that calls `dispatch(_ request:)` does not
change.

### A package behind a Cargo feature

A host can leave a package out of some builds. For example, an account
package can be useful on iOS and Android, but not in a web build, where it only
makes the binary larger. The package is then an optional dependency:

```toml
[features]
account = ["dep:account"]

[dependencies]
account = { path = "../account", optional = true }
```

The host puts `#[cfg]` on each item that refers to the package:

```rust,ignore
#[effect(facet_typegen)]
pub enum Effect {
    Render(RenderOperation),
    #[cfg(feature = "account")]
    #[effect(nested(app = account::App))]
    Account(account::Effect),
}
```

The macro copies the `#[cfg]` to all the code that it generates for the variant.
If the feature is off, that code does not refer to the package at all, so the
host compiles without it. The host's `Event`, `Model` and `ViewModel`, and the
code in `update` and `view` that delegates to the package, need the same
`#[cfg]`.

**The shell types must be generated with the same features as the core.** If a
variant is removed, the variants after it have a different index when they are
serialized. A shell with the wrong types then reads the wrong effect. Nothing
checks this. A host that has builds with and without the package thus needs one
set of generated types for each.

The request ids need no extra work. A removed nested variant takes no flat
indices, because the macro cannot count the variants of a child that is not in
the build. The ids only have to agree within one build of the core, which makes
them and reads them.

### What the spike shows

The spike on this branch covers Rust and Swift. It shows these results:

- The macro expansion of a nested variant, with flat indices and the constant
  assertion.
- The flat index of each variant, from `variant_index` and from
  `variant_name`.
- The path of each variant, from `name` and from `variant_name`, with one and
  with two levels of nesting.
- A host with `#[cfg]` on its nested variants. The host compiles when the
  package of a removed variant does not exist.
- A round trip over the bincode bridge. A child `GetToken` gets flat index 3,
  the resolve continues the child's command, and the model and the view
  change.
- A round trip over the bridge with two levels of nesting. The host holds
  `Account`, which holds `Profile`. A `Profile` request gets flat index 4, and
  its resolve continues the `Profile` command, which renders as
  `Account(Profile(Render))`.
- The errors `WrongEffect` and `NoSuchEffect` with flat indices.
- The test helpers that give the child effect.
- The same child `App` runs standalone through its own bridge. Its
  `GetToken` gets variant index 1 standalone, and flat index 3 in the host.
- The standalone package generates in ROOT, and its Swift build compiles. A
  package that annotates itself with a namespace also compiles, with the
  layout of [#720](https://github.com/redbadger/crux/pull/720) (see
  [A package that runs standalone](#a-package-that-runs-standalone)).
- The namespace of a nested variant from `nested(app = ...)`: the variant name
  by default, and the `namespace` argument as an override. The pins of the
  child effect, `Event` and `ViewModel`. A child's own attribute that agrees
  with the namespace of the variant, and the error for one that does not.
- A host operation that returns a type of a grandchild, and an operation of
  one child that returns a type of a later child. Both types go in the
  namespace of their own app, because `register_app` pins every nested app
  before it registers anything.
- The compile error if a variant does not hold `<A as App>::Effect`.
- Swift output that compiles, with a shell type that implements both
  `EffectHandler` protocols. The shell code is in a module of its own that
  imports the host module and `Account`, and it qualifies the names that both
  modules declare.
- The doc comment of a nested variant on the matching member of the host's
  `EffectHandler`.
- The errors for two effects in one namespace (a child or a grandchild in the
  namespace of the host), for a type that the host and the child share, for one
  app under two namespace names, and for a nested effect in Kotlin, TypeScript
  and C#.
- `Effect::Account` and `Effect::from` give the same `Account(Render)`, and a
  render of the child crosses the bridge as `Account(Render)`.
- The shell render lift in the Swift `Core`. A source check shows that
  `Core.process` handles `.render` and `.account(.render)` as renders, and
  the shell code in the compile test calls `Core.process` with a nested
  render.
- A host with no render variant of its own, and a child that has one. Swift
  still gets a `Core`, which handles `.account(.render)`, and the output
  compiles.
- Two levels of nesting for the render path. The host holds `Account`, which
  holds `Profile`, and `Core` handles `.render`, `.account(.render)` and
  `.account(.profile(.render))`. The Swift output compiles.
- An enum with no nested variant expands as it does before the spike.

The example `examples/counter-account` in [#718](https://github.com/redbadger/crux/pull/718) is a preview of
[Next steps](#next-steps) item 7. A counter host nests an account package,
with a Swift shell and a Leptos shell. The example shows these results:

- The package has no namespace attribute, and the host names the namespace
  with `#[effect(nested(app = account::App))]`. The Swift types of the
  `Account` module are the same as with a package that annotates itself.
- The example needs no change to the spike. The macro helpers, the `crux_kv`
  operations and the Swift plugins work unchanged. The Swift output compiles,
  and `just apple/build` and the CI path succeed.
- The host `Effect` has `Render`, `KvGet`, `KvSet` and a nested `Account`
  effect, which has `Render`, `KvGet`, `KvSet` and `KvDelete`.
  `VARIANT_COUNT` is 7. The host `KvGet` gets flat index 1, and the `Account`
  `KvGet` gets flat index 4.
- The same `account::App` runs standalone through its own `Core` and bridge.
  There, its `KvGet` gets variant index 1, and its render is a plain `Render`.
- The host and the package both use the `crux_kv` operations. The shell gets
  a `kvGet` on `App.EffectHandler` and one on `Account.EffectHandler`, and it
  keeps two stores apart (with the key prefixes `counter.` and `account.`).
- The Leptos shell passed a full click-through in Chrome. Typing renders only
  through `Account(Render)`. Sign in, increment and sign out work, and the two
  stores stay apart.
- The Swift shell passed the same click-through on macOS and in the iOS
  simulator. Typing renders only through `Account(Render)`, so the generated
  `Core` handles the nested render at run time. The user and the count come
  back after a relaunch.
- The host learns of a sign in or a sign out from the output events of the
  package (see
  [How the host learns what the package did](#how-the-host-learns-what-the-package-did)).
  The output events need no change to the spike. They do not cross the
  bridge, and the generated Swift does not contain them.
- On sign out, the package renders, and the host renders its own change. Thus
  one event gives two renders, which is harmless.

The spike does not cover Kotlin, TypeScript or C#. Type generation for these
languages rejects a nested effect with an error. A TypeScript version of the
spike was built and then set aside, because it showed no change to the
design. [Next steps](#next-steps) gives what it found. The
spike tests do not run the generated Swift `Core`, so they show the nested render only in the
source and at compile time. The example in #718 runs it on macOS and iOS.
The spike also does not test a nested variant that is not
the last variant, the same child nested twice, a renamed variant on a render
path, or the constant assertion when it fails.

## Drawbacks

**The 256 limit counts the children.** A host with a large child has fewer
indices for its own variants. The constant assertion reports the problem at
compile time, but the message is about the host, not the child that made it
too large.

**A Rust shell must match the nested render.** With the shell lift, Rust
shells and Rust tests see `Account(Render)`. A host test uses
`expect_account().expect_render()`, not `expect_render()`. A Rust shell also
writes each nested arm by hand. In the Leptos shell of the example, the render
arm is `Effect::Render(_) | Effect::Account(account::Effect::Render(_))`.

**Middleware on the package's `Core` does not run in a host.** If the
package's standalone `Core` has middleware or an effect router, they do not
run when the package is nested. The host's middleware and effect router run
instead, and they see the `Account(...)` variants.

**Some names can collide.** A type called `Account` inside the module
`Account` breaks references such as `Account.EffectHandler` in Swift. Two
effects in one namespace get only one handler API, because the fixed names
are emitted once in each namespace. Thus the spike rejects two effects in
one namespace with an error, if one of them is nested. The same child nested twice in one
host gives two `From` implementations for one type, which do not compile. A
host module called `App` has the same name as the `SwiftUI.App` protocol. In a
file that imports SwiftUI, `App.X` resolves to the protocol, and the app
struct of the example must declare `SwiftUI.App`.

**The host and the package must use the same versions of `crux_core` and of
the capability crates.** The macro expansion of the host refers to the
`EffectFFI` trait of the host's `crux_core`. With two versions of
`crux_core`, the package's effect does not implement that trait. With two
versions of `crux_http`, the registry gets two Rust types that generate as
`HttpRequest` in the `crux_http` namespace. The registry rejects them with
the error `two types generate as "HttpRequest" in namespace "crux_http"`.

**Every nested effect needs a namespace.** The host gives each nested effect
a namespace, with the variant name as the default. The namespace must not
collide with the host's namespaces or with the platform's modules.

**The nesting is in the effect variant only.** The host's `Event` and
`ViewModel` hold the child's types in fields that have no mark, and the pins
make them agree with the effect. A reader of the `Event` enum does not see
that the type is nested.

## Migration

Apps that do not nest an effect do not change because of this RFC. The
dispatcher entry point `dispatch(_ effect: Effect, id: UInt32)` that each app
gets came with [#720](https://github.com/redbadger/crux/pull/720), and the move of the `Request` registration from the
macro to `register_app` came with [#719](https://github.com/redbadger/crux/pull/719). The `OperationKind` change affects
only effects in several namespaces, which only nested effects make possible
after [#719](https://github.com/redbadger/crux/pull/719) (#713).

A package that uses the generic pattern changes in these steps:

1. The package declares its own `#[effect(facet_typegen)]` enum. It becomes an
   `App`, or keeps an `update` function that returns
   `Command<Effect, Event>`.
2. The host replaces the package's flat variants with one
   `#[effect(nested(app = account::App))]` variant, which gives the
   namespace.
3. The host keeps the package's `App` as a field, and lifts the package's
   commands with `.map_effect(Effect::Account)`.
4. The shell moves the package's handler methods into a type that implements
   the package's `EffectHandler`, and gives it to the host's handler as the
   `account` member.

## Alternatives considered

### The status quo

The package is generic over the host's `Effect`, with a trait-alias bound,
and the host lists the operations flat. This works today. The host must
change when the package adds an operation, the host and the package share
each operation type, and the package cannot own its shell handler.

### Side-by-side cores

The shell runs a `Core` for each app. This is what the test behind #712 and
#713 assumed. Each app needs its own `Request` types, handler and `Core`, and
the host cannot send events to the package or hold its model. The users who
asked for packages want the package to run inside the host core.

### Independent packages with shared capability modules

Each app has its own registry, and the apps share the generated capability
modules through facet_generate's `external_packages` (the later point of
#710). This removes copies of the capability types between apps that are
built separately. It does not put a package inside a host core, so it can
complement nested effects, but it does not replace them.

### Flatten the child at macro time

The macro copies the child's variants into the host enum. The macro sees only
the tokens of the host enum, and the child enum is often in another crate, so
the macro cannot read the child's variants.

### Lift the render in Rust

Every `#[effect]` enum implements a `LiftRender` trait with `into_render` and
`from_render`. The generated `From<account::Effect>` takes a render request
out of the child and puts it into the host's `Render`. The trait finds the
render variant at run time, with a `cast_request` function that downcasts
through `Box<dyn Any>`, because the macro cannot see the operation type of a
variant and stable Rust has no specialization. If the host has no `Render`,
the request stays in `Account(Render)`.

An earlier version of the spike on this branch built this design. It works
and has no coherence problems, but it has a trap. `.map_effect(Effect::Account)` uses the tuple
constructor, which does not call `From`, so the render is not lifted and the
shell gets `Account(Render)`. Only `.map_effect(Effect::from)` lifts the
render, and the compiler accepts both. In a host with no render variant, the
render reaches the child handler's default `render`, which does nothing.
Also, every `#[effect]` expansion gets an extra implementation, so every
existing macro snapshot changes. This RFC proposes the shell lift instead,
and the spike now builds that design.

A variant of this design wraps the nested payload in a newtype, for example
`Account(Nested<account::Effect>)`. Then `Effect::Account` does not accept an
`account::Effect`, and the host must use `Effect::from`. This removes the
trap, but the variant type is less clear in a `match`, and the run-time cast
stays.

### A `#[nested]` attribute on the field of the host's `App`

The host marks the field that holds the package, for example
`#[nested] account: account::App`, and a derive on the struct generates the
pins. This reads well, because nesting is a property of the app and not of one
effect variant. The proposal does not use it, for two reasons:

- A derive on the struct cannot add to the handwritten `impl App`. So
  `register_app` cannot find the pins without a second registration entry
  point or a hook on the `App` trait.
- The host states the nesting twice, in the field and in the effect variant.

The attribute can come later and expand to the same pins. It could also
generate the delegation of `update` and `view`.

### `OperationKind` in the `crux_core` module

All effects refer to one `OperationKind` in the generated `crux_core` module,
so the host accessor needs no conversion. This changes the generated output
of every app in all four languages. It also needs a `CruxCore` module, which
an app that does not use `RenderOperation` does not have.

## Open questions

- **Where `OperationKind` lives.** The proposal is once in each namespace,
  with a conversion in the host accessor. The alternative is the `crux_core`
  module.
- **#712 and #713.** One registry holds one app since [#719](https://github.com/redbadger/crux/pull/719).
  The proposal is that this is the answer to #712, and that nested effects
  require the #713 change. Confirm both as the answer to the issues.
- **The name of the marker.** The proposal is `#[effect(nested)]`. Other
  options are `#[effect(child)]` and `#[effect(include)]`.
- **Where the host declares the nesting.** The proposal is the effect variant,
  with `nested(app = ...)`. The alternative is a `#[nested]` attribute on the
  field of the host's `App` (see
  [Alternatives considered](#a-nested-attribute-on-the-field-of-the-hosts-app)).
- **Names in errors.** Whether an error gives the path of a nested variant
  (`Account.Http`) or only its name.
- **Shell UI that a package ships.** The UI code of a package has an
  `account.Event`, but it must send a host event. Today each host gives the
  package UI a closure, for example `{ core.update(.account($0)) }`. The
  example has this closure in two shells: the Swift closure above, and
  `Callback::new(|e| set_event.set(Event::Account(e)))` in Leptos. A generated event lift in the shell would be the counterpart of
  handler composition. The proposal is to leave it out of this RFC.

## Next steps

The proposed order of PRs:

1. `OperationKind` in each namespace that has an effect, in all four
   languages (#713).
2. `Request` and `Requests` registered by `register_app` for the root effect
   (#712). [#719](https://github.com/redbadger/crux/pull/719) made this change.
3. `Core`, `CoreBridge` and the `dispatch(_ request: Request)` entry point
   emitted in the module of `Request`, with a test for a root effect in a
   namespace in all four languages. [#720](https://github.com/redbadger/crux/pull/720) made this change.
4. A release of facet_generate that has `RegistryBuilder::pin_type_in`
   ([facet-generate#456](https://github.com/redbadger/facet-generate/pull/456)).
   facet_generate 0.23.2 has it.
5. Support for `#[effect(nested(app = ...))]` and `#[effect(nested)]` in the
   macro, with flat ids, pins and test helpers.
6. Handler composition and the nested render in the type generation plugins,
   in all four languages.
7. An example with a small packaged app that also runs standalone, and a
   chapter in the book. A preview of the example is in
   [#718](https://github.com/redbadger/crux/pull/718) (`examples/counter-account`), with Swift and Leptos shells only.

The TypeScript version of the spike found these points for PR 1 and PR 6:

- TypeScript needs no conversion for `OperationKind`. The type is a union of
  strings, so the child's value is also a value of the host's type, and the
  host's accessor returns it unchanged.
- The import that facet_generate writes for the child's `Effect` also gives
  the host the child's `EffectHandler` and `EffectDispatcher`. No new import
  is necessary.
- A child module has no `Request`, so it does not get the type aliases (for
  example `str` and `uint32`) that its handler and dispatcher use.
  facet_generate declares an alias in a module only if a type of that module
  uses it. The spike added the aliases with a copy of a private table of
  facet_generate. A fix in facet_generate is better than a copy, because a
  copy does not follow facet_generate's rules for `uuid` and for a type name
  that shadows an alias.
- `serializes_output`, which decides if a module imports the serializer,
  checks only the root effect. In a host with two levels of nesting, only the
  innermost effect can serialize an output, so the function must check every
  effect. Only the TypeScript, Kotlin and C# plugins use this function.

After these steps, a package has a handler API of its own in the shell. Thus
a package could later ship the shell side of its handler. Earlier work on
shipped shell handlers was set aside, and this RFC does not bring it back. It
only makes that work possible later.
