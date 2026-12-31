# RFC: App-declared effect groups

```admonish
This RFC is **proposed**. It builds on the
[capability contracts RFC](./documented-effect-handlers.md), which names
effect groups as future work.
```

This RFC proposes that an app can put the variants of its `Effect` enum into
named groups, with `#[typegen(group = "Store")]`. Type generation then emits
one handler interface for each group. The shell writes one handler type that
holds one handler for each group and implements the other effects itself.
Type generation gives each language a way to forward the methods of each group
to its handler. A test or a preview can then replace one group with a fake and
keep the real handlers for the others.

## Why?

The generated `EffectHandler` has one method for each effect variant. A shell
implements all of them in one type. This is correct for the app, but it is not
convenient for a test or a preview:

- A SwiftUI preview needs a `Core`, so it needs an `EffectHandler`. Today the
  preview of the weather example implements every method with `fatalError`,
  because it cannot use only some of the real handlers.
- A shell test that fakes the network must also implement the key-value store,
  the timers and the location, or it must subclass the real handler.

The earlier revisions of the capability contracts RFC tried to solve this with
an interface for each capability. That RFC records why each of those designs
was not chosen. The main reason is that a capability crate cannot know which of
its operations an app uses, and a custom capability lives in the app crate. The
app is the only place that knows the groups that are useful to its shells.

## Design

The app puts a variant into a group with an attribute on the variant:

```rust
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

The rules for the attribute are:

- The group name is a string in upper camel case, because it becomes part of a
  type name in four languages. At compile time, the `#[effect]` macro rejects
  other names and unknown keys inside `typegen(...)`. It also rejects an empty
  `#[typegen()]`, and the attribute in an effect enum that does not have
  `#[effect(facet_typegen)]`.
- A nested effect (`#[effect(nested)]`) cannot be in a group, because it already
  has a handler of its own. The macro rejects this too.
- A variant can be in one group only. Variants with the same name are in the
  same group.
- The attribute changes only the generated shell code. The `#[effect]` macro
  removes it from the enums that it emits, so the Rust core does not change.

Type generation emits these types:

- `<Group>Handler` for each group, with the methods of its variants. Each
  method has the name, the signature and the doc of the `EffectHandler` method
  of today (`kvGet`, not `get`).
- `EffectHandler`, which now refines (Swift), extends (Kotlin, TypeScript) or
  inherits (C#) the group interfaces. It declares `render` and the methods of
  the variants in no group (here `getLocation`).

C# names each interface with an `I` prefix (`IStoreHandler`), as it does for
`IEffectHandler`.

The variants in no group are usually the app's own effects, such as the
location effects of the weather example. So the app implements them on its own
handler type. That type holds one handler for each group, by composition. Type
generation gives each language a way to forward the methods of each group to
the handler of that group, without a generated base class:

- **Swift:** a `GroupedEffectHandler` protocol that refines `EffectHandler`.
  It requires one get-only property for each group, and a protocol extension
  forwards each method of a group to that property.
- **Kotlin:** no generated type. The app delegates each group interface to its
  handler with class delegation (`StoreHandler by store`). This works because
  `EffectHandler` extends the group interfaces and does not declare their
  methods again. The doc comment of `EffectHandler` shows the pattern.
- **TypeScript:** a `groupedEffectHandler(groups, ungrouped)` function that
  returns an `EffectHandler`. `groups` is an object with one handler for each
  group, and `ungrouped` has the methods of the variants in no group. The
  `render` variant is in no group, so `ungrouped` can also have `render`, and
  the returned handler forwards `render` to it. If `ungrouped` has no
  `render`, `render` does nothing, as it does for any handler without
  `render`. If every other variant is in a group, `ungrouped` is optional,
  and it can have only `render`.
- **C#:** an `IGroupedEffectHandler` interface that inherits `IEffectHandler`.
  It requires one get-only property for each group, and has a default
  implementation of each method of a group that forwards to that property.
  The generated `Core` calls the handler through `IEffectHandler`, so the
  default implementations apply.

The generated properties and the keys of `groups` are in the order in which
each group first appears in the `Effect` enum. The app declares its own
properties, so it can use a different order.

In Swift, the weather shell becomes:

```swift
struct WeatherHandler: GroupedEffectHandler {
    let network: any NetworkHandler
    let store: any StoreHandler
    let time: any TimeHandler

    func getLocation(_: GetLocation) async -> Location? { /* CoreLocation */ }
}

let core = Core(handler: WeatherHandler(
    network: SessionNetworkHandler(),
    store: DeviceStoreHandler(),
    time: TaskSleepTimeHandler()
))
```

The preview has its own handler type with a fake network, a fake store and a
fixed location, and it keeps the real `TaskSleepTimeHandler`.

In Kotlin:

```kotlin
class WeatherHandler(
    network: NetworkHandler,
    store: StoreHandler,
    time: TimeHandler,
) : EffectHandler, NetworkHandler by network, StoreHandler by store, TimeHandler by time {
    override suspend fun getLocation(operation: GetLocation): Location? = TODO()
}
```

In TypeScript:

```typescript
const handler = groupedEffectHandler(
  { network: new FetchNetwork(), store: new LocalStore(), time: new TimeoutTime() },
  { getLocation: () => Promise.resolve(london) },
);
```

In C#:

```csharp
public sealed class WeatherHandler : IGroupedEffectHandler
{
    public WeatherHandler(INetworkHandler network, IStoreHandler store, ITimeHandler time)
    {
        Network = network;
        Store = store;
        Time = time;
    }

    public INetworkHandler Network { get; }
    public IStoreHandler Store { get; }
    public ITimeHandler Time { get; }

    public Task<Location?> GetLocation(GetLocation operation) => /* ... */;
}
```

If every variant is in a group, the Swift and C# types declare only the
properties, the Kotlin class only delegates, and the TypeScript call can have
one argument.

Because `EffectHandler` still has every method through the group interfaces,
one type that implements all of `EffectHandler` still compiles. An app can add
groups and change its shells only when it wants a fake. The dispatcher does
not change.

If no variant has a group, the generated code is the same as today.

Type generation rejects a group if its `<Group>Handler` or `I<Group>Handler`
is the name of a registered type or a name that the shell API uses. Thus
`group = "Effect"` and `group = "GroupedEffect"` fail. If the effect has
groups, a registered type cannot be called `GroupedEffectHandler` or
`IGroupedEffectHandler`. It cannot be called `Pick` either, because
`groupedEffectHandler` uses the TypeScript utility type with that name. Type
generation also rejects `Render` in a group, because `EffectHandler` declares
`render` itself.

Type generation also rejects a group that has the name of a variant in no
group, for example `group = "Probe"` with an ungrouped `Probe` variant. In C#,
the property of the group and the method of the variant would have the same
name, and a class cannot have both. So the app would have to implement one of
them explicitly. Swift, Kotlin and TypeScript do not have this problem, but
the rule applies to all languages, because one Rust core serves each shell. A
group can have the name of one of its own variants (`group = "Get"` on the
variant `Get`). `IGroupedEffectHandler` implements the method of that variant,
and declares the property `new`, because it hides that method.

## Drawbacks

**The methods of the groups move out of `EffectHandler`.** A reader who opens
`EffectHandler` sees `render`, the methods of the variants in no group, and a
list of group interfaces. The other methods are in the group interfaces.

**The four languages forward in four ways.** Swift and C# use a protocol or
an interface with properties, Kotlin uses delegation, and TypeScript uses a
function. Each is the usual mechanism of its language, but a reader who knows
one shell does not see the same API in the others.

**The Swift properties must have the protocol type.** A Swift property
`let network: SessionNetworkHandler` does not satisfy the requirement
`var network: any NetworkHandler { get }`. The compiler reports the missing
conformance, but the reason is not obvious to a new reader.

**Each language needs generator code.** The spike measured about 175 lines of
shared code, 150 for Swift and 110 for Kotlin. TypeScript and C# need about
140 each.

## Alternatives considered

**`#[effect(group = "Store")]`.** The spike used the name of the macro. The
attribute changes only generated shell code and never the Rust core, so
`typegen` says better what it does. It is also the word in the `facet_typegen`
feature and in `#[effect(facet_typegen)]`. And it leaves `effect` free for
options that change the Rust code.

**Groups by crate.** Type generation could group the variants by the crate
that defines the operation. A custom capability lives in the app crate,
together with the app's other operations, so the crate is not a useful group.
The capability contracts RFC records the other designs with one interface for
each capability.

**A group key that is an identifier, not a string.** `group = Store` looks like
a path to a type, and readers and rust-analyzer would look for a `Store` type.
A string is the usual form for a name in an attribute, as in
`#[serde(rename = "...")]`.

**A concrete composite with an `UngroupedHandler`.** An earlier revision of
this RFC generated an `UngroupedHandler` for the variants in no group, and a
concrete `GroupedEffectHandler` that took one handler for each group and one
for `ungrouped`:

```swift
GroupedEffectHandler(
    network: OfflineNetwork(),
    store: InMemoryStore(),
    time: TaskSleepTimeHandler(),
    ungrouped: FixedLocation()
)
```

The variants in no group are usually the app's own effects. With this design,
the app needed a separate type for them, and that type had a generated name
that says nothing about the effects. The app's own effects belong on the app's
own handler type, and the composition design puts them there.

**An abstract base class.** Type generation could emit an abstract class that
holds the group handlers, forwards their methods, and leaves the methods of
the variants in no group abstract. The app would subclass it. A Swift
protocol cannot hold stored properties, so Swift would need a class, and the
app's handler could not be a struct. The app's handler could also not have a
different base class. Composition with a protocol or an interface does not
have these limits.

**A composite with a parameter object, or in alphabetical order.** A parameter
object (`{ store, network }`) is not sensitive to order, but it adds a public
type in each language. Alphabetical order does not change when the app moves a
variant, but it is less obvious to the reader of the enum. In the composition
design, the app declares the properties and the parameters of its own type,
so the generated order does not constrain the app. TypeScript uses an object
for the groups.

**No forwarding.** Each shell could write its own forwarding methods. This is
about one line for each variant in Swift, TypeScript and C#, and every app
would write the same code.

## Unresolved questions

- Is `GroupedEffectHandler` the correct name for the Swift protocol, the C#
  interface (`IGroupedEffectHandler`) and the TypeScript function
  (`groupedEffectHandler`)? `AppHandler` and `EffectHandlers` are other
  options.
