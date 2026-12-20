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
/// Kotlin does not let a class have the name of the interface that holds it
/// either, so the class of the variant `Effect` is also `Effect.Effect_`.
#[cfg(feature = "facet_typegen")]
mod facet_variant_named_like_its_effect;

/// An app whose effect has variants with the names of keywords, such as `Class`
/// and `When`. The generated code uses the name of a variant, in
/// `lowerCamelCase`, for a handler method and for a variable. The name must be
/// changed or escaped where the language does not accept it.
#[cfg(feature = "facet_typegen")]
mod facet_variant_named_like_a_keyword;

/// An app whose effect has a name that is not in `UpperCamelCase`. In C#, the
/// record of the effect `my_effect` is `MyEffect`. The C# module name
/// `example.shared` is also not in `UpperCamelCase`, and its namespace is
/// `Example.Shared`.
#[cfg(feature = "facet_typegen")]
mod facet_effect_named_in_snake_case;

/// An app whose effect has a variant removed by `#[cfg]`, followed by a variant
/// that stays. The generated code must not refer to the removed variant, and it
/// must read the variant indexes written by serde.
#[cfg(feature = "facet_typegen")]
mod facet_effect_with_cfg;

/// An app that puts its effects into handler groups with
/// `#[typegen(group = "...")]`.
#[cfg(feature = "facet_typegen")]
mod facet_groups;

/// An app that puts its effects into handler groups, with its effect in the
/// namespace `Feature`. The group handlers and `EffectHandler` go in
/// `Feature`, and `Core` goes in ROOT. One group carries an operation of
/// `crux_http`, whose types are in a third namespace.
#[cfg(feature = "facet_typegen")]
mod facet_groups_in_a_namespace;

/// Effects in two namespaces that carry the same capability operations
/// (crux#710). The ROOT effect and the `Feature` effect both carry
/// `RenderOperation` and `HttpRequest`. Each capability type has one home,
/// the namespace of its crate, so both effects can refer to it. ROOT and
/// `Feature` refer to the capability namespaces, and these refer to neither,
/// so the Swift package has no cycle.
///
/// The test registers the ROOT app with `register_app`. It registers the
/// types of the `Feature` effect by hand, as `#[effect(facet_typegen)]` does,
/// but it does not record the `Feature` effect with `register_effect`. A
/// registry holds one effect, and `build` rejects a second one.
#[cfg(feature = "facet_typegen")]
mod facet_effects_in_two_namespaces;

/// An app whose types are all in the namespace `Feature`, as the types of a
/// package are. Its `Event`, `ViewModel`, effect and operation are in
/// `Feature`, but `Request` and `Requests` are in ROOT. The handler API goes in
/// `Feature`, and `Core`, `CoreBridge` and `dispatch(request)` go in ROOT, so
/// the generated code must build in every shell language.
#[cfg(feature = "facet_typegen")]
mod facet_namespaced_root_effect;

/// SPIKE: nested effects. A host app whose effect holds the effect of a
/// packaged `Account` app in a variant marked `#[effect(nested)]`. The host and
/// the child both carry `Http` and `Render`.
///
/// Only Swift supports a nested effect. The other languages reject it with an
/// error.
#[cfg(feature = "facet_typegen")]
mod facet_nested_effect;

/// SPIKE: nested effects. A host with no render variant of its own, and a
/// child that has one. Swift still gets a `Core`, which handles the render of
/// the child.
#[cfg(feature = "facet_typegen")]
mod facet_nested_render_only_in_the_child;

/// SPIKE: nested effects. A child effect in the namespace of its host, with a
/// different name (`AccountEffect` beside `Effect` in `App`), because the
/// variant gives the child the namespace of the host. The plugins emit the
/// handler API once in each namespace, so the child would get none.
#[cfg(feature = "facet_typegen")]
mod facet_nested_effect_in_the_host_namespace;

/// SPIKE: nested effects. A grandchild in the namespace of the host: the host
/// in `App` holds `Account`, which gives `ProfileEffect` the namespace `App`.
/// Each child is in a namespace other than its direct host's, but two effects
/// share `App`. Also a grandchild whose own attribute puts it in ROOT.
#[cfg(feature = "facet_typegen")]
mod facet_nested_grandchild_in_the_host_namespace;

/// SPIKE: nested effects. Two levels of nesting: the host holds `Account`,
/// which holds `Profile`. Each of the three effects has a render variant, and
/// each child gets the namespace of its variant.
#[cfg(feature = "facet_typegen")]
mod facet_nested_effect_two_levels;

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

/// An error from `register_app` has one `type generation failed:` prefix.
#[cfg(feature = "facet_typegen")]
mod facet_register_error;

/// SPIKE: nested effects. A child effect in the same namespace as its host,
/// where both FFI enums are called `Effect` in the registry. Also two children
/// in one namespace.
#[cfg(feature = "facet_typegen")]
mod facet_nested_effect_in_the_same_namespace;
