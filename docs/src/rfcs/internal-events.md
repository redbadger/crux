# RFC: One marker for events that the shell never sends

```admonish
This RFC is **proposed**. A spike (commit `ywvnmnvl`,
`spike(macros): the #[event] attribute macro`) is evidence for the design. It
is not the final implementation.
```

This RFC proposes an `#[event]` attribute macro for the `Event` enum of an app.
The macro derives `Facet`, `Serialize` and `Deserialize`, and it turns one
marker on a variant, `#[event(internal)]`, into the attributes that serde and
facet each need to hide the variant from the shell.

Today an event that the shell never sends needs two attributes, and sometimes a
third:

```rust
#[derive(Facet, Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
#[repr(C)]
pub enum Event {
    Get,
    Increment,

    #[serde(skip)]
    #[facet(skip)]
    Set(#[facet(opaque)] crux_http::Result<crux_http::Response<Count>>),
    #[serde(skip)]
    #[facet(skip)]
    Update(#[facet(opaque)] Count),
}
```

With the proposal, the same enum is:

```rust
#[event]
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Event {
    Get,
    Increment,

    #[event(internal)]
    Set(crux_http::Result<crux_http::Response<Count>>),
    #[event(internal)]
    Update(Count),
}
```

The generated Swift, Kotlin and TypeScript are byte-identical for the two
forms.

The main value of the macro is correctness, not fewer lines. It removes the
one silent failure that the pair of attributes allows (`serde(skip)` without
`facet(skip)` on a payload that implements `Facet`), and the developer no
longer needs to know which payloads need `opaque`. The line savings are a
smaller benefit. They are largest for an enum that does not group its events.
An enum that groups its events usually has one or two skipped variants, so
there the macro saves about two lines for each group.

## Why?

### Two derives read two sets of attributes

Some events come from the shell. Others come from inside the core: the result
of a capability, or an output event that a packaged app sends to its host. The
shell never sends the second kind, so the bridge must not deserialize them, and
type generation must not emit them.

serde's derive does not read `#[facet]` attributes, and facet's derive does not
read `#[serde]` attributes. So each variant of the second kind needs both:

- `#[serde(skip)]` makes serde refuse the variant when it deserializes, and
  removes the need for the payload to implement `Serialize` and `Deserialize`.
- `#[facet(skip)]` makes facet_generate drop the variant from the generated
  shell type. serde uses two different variant indexes when an enum has a
  skipped variant (serde#2614). `Serialize` writes the declaration index, which
  counts the skipped variants. `Deserialize` reads the position among the
  variants that are not skipped. facet_generate 0.23.0 mirrors this in the
  generated Swift, Kotlin, TypeScript and C#. The generated code reads the
  declaration index, which is what Rust writes, and writes the position, which
  is what Rust reads (see `wire_indexes` in
  `src/generation/bincode/mod.rs`). The two indexes are equal when no skipped
  variant comes before the variant.
- `#[facet(opaque)]` on a field is necessary only when the field type does not
  implement `Facet`. facet 0.46.5's derive needs every field type of a variant
  to implement `Facet`, even when the variant has `#[facet(skip)]`. The
  `opaque` attribute removes that requirement. On a field type that implements
  `Facet` it changes nothing: when a redundant `opaque` was removed from the
  counter-account example, the generated Swift stayed identical.

### When the attributes disagree

Each mistake that a developer can make with the pair has a different result.

| Attributes on the variant | Payload | Result |
| --- | --- | --- |
| `serde(skip)` only | implements `Facet` | The variant is in the generated shell type. A shell can send it, and the core fails at run time when it deserializes the event. |
| `serde(skip)` only | does not implement `Facet` | Compile error from facet's derive. |
| `facet(skip)` only | does not implement serde | Compile error from serde's derive. |
| `facet(skip)` only | implements serde | The core accepts the variant, but the shell cannot see it. |
| both, no `opaque` | does not implement `Facet` | Compile error from facet's derive. |

The first row is the only silent failure. It shows at run time, when a shell
sends the event, far from its cause. The fourth row is harmless today, but it
leaves a variant in the core's public deserialization surface that nothing
documents.

The repo has no drift today. Each `serde(skip)` without a `facet(skip)` is on a
type that does not derive `Facet`. The pair stays correct only because every
author remembers both attributes, and code review checks them.

### The current way to reduce the noise

The weather example groups its internal events in enums that derive nothing,
held by one skipped variant with an opaque field:

```rust
#[serde(skip)]
#[facet(skip)]
Local(#[facet(opaque)] LocalWeatherEvent),
```

`LocalWeatherEvent`, `FavoriteWeatherEvent` and `InitializingEvent` use this
pattern. The counter-account example (open PR #718) uses it for two groups in
its account package: `Internal(InternalEvent)` for capability results, and
`Output(OutputEvent)` for the events that the package sends to its host
(`SignedIn`, `SignedOut`).

The pattern reduces the attributes to one set for each group. The group can
hold more groups at no extra cost. serde and facet both stop at the skipped
variant, so an enum inside `InternalEvent` needs no derives and no attributes,
and it does not change the generated shell types.

The constructors do not need a wrapper closure. counter-account lifts a command
into the outer event with `map_event`:

```rust
let load = KeyValue::get(USER_KEY)
    .then_send(InternalEvent::UserLoaded)
    .map_event(Event::Internal);

KeyValue::get(count_key(&user))
    .then_send(move |result| InternalEvent::CountLoaded { user, result })
    .map_event(Event::Internal)
```

With `impl From<OutputEvent> for Event`, an output event is one call:

```rust
Command::event(OutputEvent::SignedIn(user).into())
```

The pattern has small costs:

- `map_event` (`crux_core/src/command/mod.rs`) hosts the inner command as one
  extra task. That is one small allocation and one extra poll for each
  command, which does not matter for a request that the shell answers once.
- The other form, `then_send(|r| InternalEvent::UserLoaded(r).into())` with
  `impl From<InternalEvent> for Event`, has no cost at run time, but it needs
  the `From` impl and brings back the closure.
- `update` gets one more level of `match`.
- The one set of attributes that remains still has the same failure modes.

With groups, an enum usually has one or two skipped variants. The macro then
saves about two lines for each group, not three for each variant.

The pattern is useful for structure, and the proposal does not replace it. The
book will recommend grouping first, as the structure for internal and output
events, whether or not the macro is accepted. It will then present the macro as
an optional extra. The macro makes the last set of attributes for each group one
marker, and removes its failure modes.

## Design

### The macro

`#[event]` goes on the event enum, above its other `derive` attributes. It
takes no arguments. It does these things:

1. It adds `#[derive(::facet::Facet, ::serde::Serialize, ::serde::Deserialize)]`.
2. It adds `#[repr(C)]`, unless the enum already has a `repr` attribute. Facet
   needs an explicit representation on an enum.
3. It replaces each `#[event(internal)]` on a variant with `#[serde(skip)]` and
   `#[facet(skip)]`.
4. It adds `#[facet(opaque)]` to each field of a marked variant. This is
   harmless on a field type that implements `Facet`, so the developer does not
   need to know which payloads implement it.

A marked variant can go anywhere in the enum, before or after the variants
that cross the FFI, because the generated code uses the same variant indexes
as serde on each side of the wire. So the macro needs no rule about the order
of variants.

All other attributes stay as they are. This includes `#[facet(..)]` and
`#[serde(..)]` attributes on the enum, for example
`#[facet(facet_generate_attrs::namespace = "...")]` or
`#[serde(rename_all = "...")]`, and attributes and doc comments on the
variants.

### The names

The macro is `#[event]`, next to `#[effect]`, and the marker is
`#[event(internal)]`. `internal` means that the shell never sends the event. It
does not mean that the event stays inside its package: an output event, which a
package sends to its host, is also marked `internal`. The doc comment of the
macro must give this definition.

We considered these other markers:

- `#[event(skip)]` matches the two attributes that the macro writes, but it does
  not say why the variant is skipped.
- `#[event(core)]` and `#[event(not_from_shell)]` say who sends the event, but
  `internal` is the word that apps already use for these events.
- A bare `#[internal]` does not show which macro reads it.

### Why the macro goes on the enum

The marker cannot be an attribute macro of its own on the variant. rustc
refuses an attribute macro in that position ("expected non-macro attribute,
found attribute macro"). An attribute macro on the enum can read and remove
the marker before rustc resolves it.

A derive macro cannot do the job either. A derive adds items next to the enum,
but it cannot change the enum, so it cannot add `#[serde(skip)]` for serde's
derive to read.

### Why the macro adds the derives

A derive that is written above an attribute macro sees the enum before the
macro rewrites it. If `#[derive(Serialize)]` were above `#[event]`, serde would
see no `#[serde(skip)]`, and the build would fail. If the macro adds the three
derives itself, they always come after the rewrite. `#[effect]` does the
same for its FFI enum: it emits the `::serde` derives and the facet attributes
(`crux_macros/src/effect/macro_impl.rs`).

Derives that do not read serde or facet attributes, for example `Debug` or
`Clone`, work above or below `#[event]`. The trybuild pass case in the spike
puts `Debug` above the macro and `Clone` below it.

### Errors

The spike gives a compile error, with a span, for each of these:

- `#[event]` on an item that is not an enum: "`#[event]` can only be used on an
  enum".
- An argument on `#[event]` itself.
- A marker other than `#[event(internal)]`, for example `#[event(private)]` or
  a bare `#[event]` on a variant: "unknown marker `#[event(private)]`; the only
  marker is `#[event(internal)]`".
- A `derive` below `#[event]` that names `Facet`, `Serialize` or
  `Deserialize` (by any path): "`#[event]` already derives `Serialize`; remove
  it from this `derive`". Without this check, the developer gets a
  conflicting-implementation error that does not name the cause.

The macro cannot see a `derive` above it. If that derive names `Facet`, facet's
own error appears: "Facet requires enums to have an explicit representation".
A trybuild case in the spike pins this message, so that a reviewer sees any
change to it.

The spike uses `syn::Error::into_compile_error`, as `#[derive(Operation)]` does
with darling. It does not use `proc_macro_error`. The errors are then plain
token streams, which the unit tests compare with insta snapshots.

### How it composes with event groups

The marker works on any variant, so it marks the variant that holds a group as
well as it marks a single event:

```rust
#[event]
#[derive(Debug)]
pub enum Event {
    SignIn { name: String },
    #[event(internal)]
    Internal(InternalEvent),
    #[event(internal)]
    Output(OutputEvent),
}
```

`InternalEvent` and `OutputEvent` still derive nothing. An app can use groups
where they help the structure, single marked variants where they do not, or
both in one enum.

### `Facet` is derived unconditionally

`#[effect(facet_typegen)]` derives `Facet` on its FFI enum only when the app
crate enables its `facet_typegen` feature (it emits
`#[cfg_attr(feature = "facet_typegen", derive(::facet::Facet), ...)]`). That
gate exists because the FFI enum is generated code that only type generation
needs.

The example apps derive `Facet` on `Event` and `ViewModel` unconditionally:
`facet` is an ordinary dependency of each shared crate, not an optional one.
The spike follows the apps and derives `Facet` unconditionally. See the open
questions.

### The spike

The spike implements the macro in `crux_macros` (`src/event/`), with insta
snapshot tests of the expansion and of each error. `crux_core` exports it as
`crux_core::macros::event`, next to `effect`, through the existing
`pub use crux_macros as macros`. trybuild cases in `crux_core/tests/ui` check
a passing enum (including that serde refuses an internal variant) and the
errors as rustc shows them.

The spike converts three examples:

- `notes` has three internal variants. One of them holds `TimerOutcome`, which
  does not implement `Facet`. The other two hold a `Result` whose types
  implement `Facet`.
- `counter-http` has two internal variants whose payloads do not implement
  `Facet` (`crux_http::Result<..>` and the app's `Count`), so they need
  `opaque`.
- `weather` shows the marker on single variants and on group variants in one
  app. Six event enums use the macro. The marker is on single events
  (`OnboardEvent::SecretStored`, `ActiveEvent::SecretDeleted`,
  `FavoritesScreenEvent::Persisted`, `AddFavoriteEvent::DebounceComplete` and
  `AddFavoriteEvent::SearchResult`) and on the variants that hold a group
  (`Event::Initializing`, `HomeEvent::Local` and
  `HomeEvent::FavoritesWeather`). The group enums `InitializingEvent`,
  `LocalWeatherEvent` and `FavoriteWeatherEvent` still derive nothing. Event
  enums with no internal variant, such as `FavoritesWorkflowEvent`, keep
  their manual derives.

For `notes` and `counter-http`, the codegen binary gives byte-identical Swift,
Kotlin and TypeScript before and after the conversion. For `weather`, the only
difference is the doc comment of `HomeEvent`, which named the two attributes
and now names the marker. Type generation copies that doc comment into each
shell.

## Drawbacks

**One more macro to learn.** A reader who knows serde and facet now meets a
third vocabulary on the event enum. The doc comment of the macro lists the
attributes that it writes, so the expansion is not hidden.

**A placement rule.** `#[event]` must be above any derive that reads serde or
facet attributes. The macro catches the common mistake (a duplicate derive
below it), but not a derive above it.

**Fixed dependency names.** The macro writes `::facet` and `::serde` paths, so
the app crate must depend on both under those names. `#[effect]` already has
the same requirement, and every example app meets it.

**Two mechanisms for one job, during migration.** Until every example and the
book use the marker, readers see both forms.

## Alternatives considered

**Keep the attributes and add guidance.** Group internal events in a derive-less
enum held by one skipped variant, as weather and counter-account do. This
reduces the attributes to one set for each group. With `map_event` or a `From`
impl, the constructors stay short, and the cost is the `map_event` wrapper or
the `From` impl, and one more level of `match`. Each set of attributes that
remains still has the failure modes above, and the developer still decides
where `opaque` is necessary. This alternative is not exclusive with the
proposal: we recommend grouping in either case, and the macro removes the
failure modes of the attributes that grouping leaves.

**Separate the shell's event type from `App::Event`.** The shell type derives
everything, and the internal type derives nothing. This is the cleanest split,
because a variant that the shell cannot send would then not exist in the
shell's type. It changes the `App` trait and the bridge, which bounds
`A::Event: Deserialize` throughout `crux_core/src/bridge/mod.rs`. We defer it:
it is a larger change, and the proposal does not prevent it later.

**Serialize with facet instead of serde.** Only facet attributes would then
exist. No facet crate writes bincode, which the bridge uses. facet-postcard is
a different format, and it is at 0.50-rc, while Crux pins facet 0.46.5. Crux cannot
use it now.

**Make facet read serde attributes.** facet 0.46.5 does not do this. If a later
facet does, `#[serde(skip)]` alone would hide a variant from both, and this
proposal would reduce to the derive and `repr` parts.

## Open questions

1. **`Facet` behind a feature.** Do we want the macro to emit
   `#[cfg_attr(feature = "facet_typegen", derive(::facet::Facet))]`, as
   `#[effect]` does, so that an app without type generation does not depend on
   facet? The facet attributes on the enum and the variants would then need
   the same gate, because without the derive nothing registers the `facet`
   helper attribute. The examples derive `Facet` on `Event` unconditionally
   today.
2. **Other types and attributes.** `ViewModel` and the types that it holds also
   need `Facet`, `Serialize`, `Deserialize` and `#[repr(C)]` on each enum. A
   companion macro could add those, but it would have no marker to rewrite, so
   its value is smaller. `Model` never crosses the boundary and needs nothing.
   Attributes on the enum, such as `rename` or a
   `facet_generate_attrs::namespace`, pass through today. Do we want the
   macro to accept a short form for any of them?
3. **Explicit derives.** The spike refuses a `derive` of `Facet`, `Serialize`
   or `Deserialize` below the macro. An alternative is to drop the duplicate
   and continue, but a silent fix hides a misunderstanding of what the macro
   does. A derive above the macro cannot be detected, and facet's error for it
   is not clear. The check also does not look inside
   `#[cfg_attr(.., derive(..))]`. Is a note in the docs enough?
4. **Redundant manual attributes.** During migration, a marked variant can
   keep a manual attribute. facet accepts a second `#[facet(skip)]` or
   `#[facet(opaque)]` with no error. serde refuses a second `#[serde(skip)]`
   with "duplicate serde attribute `skip_serializing`", and the span points at
   `#[event]`, not at the variant. Do we want the macro to refuse a manual
   `serde(skip)` on a marked variant with its own message, or to not add the
   attribute that is already there?
5. **Help to lift a group into `Event`.** The macro could write
   `impl From<InternalEvent> for Event` for a variant that asks for it, for
   example with `#[event(internal, from)]`. It cannot do this for each marked
   variant, because two variants with the same payload type would give two
   conflicting impls. The impl shortens `Command::event(..)` and
   `ctx.send_event(..)`. It adds little to `then_send`, where
   `.map_event(Event::Internal)` is already one call. The `From` derive of
   `derive_more` writes the same impl. Is the impl worth an option in this
   macro? In the other direction, the macro has nothing useful to write: one
   `match` arm in `update` takes the group out of `Event`, and the compiler
   checks that arm.

## Next steps

1. Decide the `Facet` gate (open question 1).
2. Replace the spike with the final implementation, with the doc comment and
   the tests.
3. Convert the remaining examples:
   - `counter-routing` and `counter-middleware` (the same shape as
     `counter-http`).
   - `counter-account`, after PR #718 merges.

   Group the internal events of `notes`, `counter-http` and `counter-routing`
   in an `InternalEvent`, so that the examples show what the book recommends.
4. Update the book pages that describe the two attributes:
   - `part-2/app_lifecycle.md` says that `Initializing` is marked
     `#[serde(skip)]` and `#[facet(skip)]`. The weather code that the page
     includes now uses `#[event(internal)]`.
   - `part-2/nested_state_machines.md` says the same about
     `HomeEvent::Local` and `HomeEvent::FavoritesWeather`, and the included
     code has changed in the same way.
   - `part-4/typegen.md` ("Skipping and opaque types") explains `facet(skip)`
     and `facet(opaque)` with the counter-middleware event. It stays correct
     until counter-middleware is converted.
5. Recommend grouping first in the book, with the macro as an optional extra.
6. Update the crux-core skill rule about internal events.
