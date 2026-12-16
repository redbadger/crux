#[cfg(feature = "facet_typegen")]
mod facet_shared;

#[cfg(feature = "facet_typegen")]
mod facet_test;

/// An effect with nothing to render has no view loop to own, so it gets no
/// `Core` — but it keeps the handler API, so the shell can drive the
/// dispatcher itself.
#[cfg(feature = "facet_typegen")]
mod facet_no_render;

/// Types only the generated shell API names. `Probe` is at the root and
/// resolves with `kit::Presence`, and the view model is in `ui`, so the
/// app's module refers to neither namespace except through the handler API and
/// `Core` — and has to import both all the same.
#[cfg(feature = "facet_typegen")]
mod facet_plugin_referenced_types;

/// A format that only the generated shell API uses. `Elapsed` resolves with
/// `Option<u64>`, and no type of the app's module has a field of that format.
/// The dispatcher serializes the output, so the module must still declare
/// what the format needs in each language: for example, the TypeScript
/// `Optional` and `uint64` aliases and the bincode helpers for an option.
#[cfg(feature = "facet_typegen")]
mod facet_plugin_referenced_formats;

/// The generated handler API claims a handful of names, so a shared type
/// cannot also use them.
#[cfg(feature = "facet_typegen")]
mod facet_clash_test;

/// A request effect whose output is `()` should generate a Swift dispatcher
/// arm without a `let output =` binding of type `Void`.
#[cfg(feature = "facet_typegen")]
mod facet_swift_unit_output;

/// An app whose effect has a variant named like the effect, and a variant
/// named `Value`. C# does not let a member have the name of the type that
/// holds it (CS0542). So the record of the variant `Effect` is
/// `Effect.Effect_`, and the property of the record `Effect.Value` is
/// `Value_`.
///
/// These tests do not compile the Kotlin. For this effect, facet-generate
/// writes a Kotlin class `Effect` inside the interface `Effect`, and `kotlinc`
/// rejects it.
#[cfg(feature = "facet_typegen")]
mod facet_variant_named_like_its_effect;

/// An app whose effect has a name that is not in `UpperCamelCase`. In C#, the
/// record of the effect `my_effect` is `MyEffect`. The C# module name
/// `example.shared` is also not in `UpperCamelCase`, and its namespace is
/// `Example.Shared`.
#[cfg(feature = "facet_typegen")]
mod facet_effect_named_in_snake_case;

/// Effects in two namespaces that carry the same capability operations
/// (crux#710). The ROOT effect and the `Feature` effect both carry
/// `RenderOperation` and `HttpRequest`. Each capability type has one home,
/// the namespace of its crate, so both effects can refer to it. ROOT and
/// `Feature` refer to the capability namespaces, and these refer to neither,
/// so the Swift package has no cycle.
///
/// The test registers the ROOT app with `register_app`. It registers the
/// types of the `Feature` effect by hand, as `#[effect(facet_typegen)]` does,
/// with two differences:
///
/// - It does not register `Request<EffectFfi>` or `Requests<EffectFfi>`.
///   Reflection generates one type for each generic type, so a registry
///   cannot hold `Request` for two effect enums.
/// - It does not record the `Feature` effect with `register_effect`. The
///   operation-kind accessor of a second effect refers to `OperationKind`,
///   which only the module of the first effect declares.
#[cfg(feature = "facet_typegen")]
mod facet_effects_in_two_namespaces;

/// An app whose effect uses every operation of `crux_http`, `crux_kv` and
/// `crux_time`, including the deprecated enum-shaped ones. Each capability
/// crate puts its types in a namespace named after the crate, and the
/// generated code must build in every shell language.
#[cfg(feature = "facet_typegen")]
mod facet_capability_crates;

/// Helpers that compile generated code with the toolchain of each shell
/// language. A test skips a toolchain that is not installed, unless
/// `CRUX_REQUIRE_SHELL_TOOLCHAINS` is set.
#[cfg(feature = "facet_typegen")]
mod toolchain;

/// The generated `OperationKind` type and accessor are in every shell, so an
/// effect variant cannot take the name, in any spelling that a language emits.
#[cfg(feature = "facet_typegen")]
mod facet_variant_clash_test;
