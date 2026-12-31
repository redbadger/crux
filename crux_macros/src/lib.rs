#![deny(clippy::pedantic)]

mod capability;
mod effect;
mod event_name;
mod operation;

use capability::capability_impl;
use proc_macro::TokenStream;
use proc_macro_error::proc_macro_error;
use syn::{Ident, ItemEnum, parse_macro_input};

/// Generates an effect type matching the enum definition provided,
/// whilst supplying all the necessary decorations and additional trait implementations.
///
/// Use `facet_typegen` as an argument if you want to opt in to the built-in foreign type generation.
///
/// e.g.
/// ```rust
/// # use crux_core::{render::RenderOperation};
/// # use crux_core::macros::effect;
/// # use crux_http::protocol::HttpRequest;
/// # #[derive(Default)]
/// # struct MyApp;
/// # pub enum MyEvent {None}
/// # impl crux_core::App for MyApp {
/// #     type Event = MyEvent;
/// #     type Model = ();
/// #     type ViewModel = ();
/// #     type Effect = MyEffect;
/// #     fn update(
/// #         &self,
/// #         _event: Self::Event,
/// #         _model: &mut Self::Model,
/// #     ) -> crux_core::Command<MyEffect, MyEvent> {
/// #         unimplemented!()
/// #     }
/// #     fn view(&self, _model: &Self::Model) -> Self::ViewModel {
/// #         unimplemented!()
/// #     }
/// # }
/// #[effect(facet_typegen)]
/// pub enum MyEffect {
///     Render(RenderOperation),
///     Http(HttpRequest),
/// }
/// ```
///
/// To leave an effect out of a build, put `#[cfg]` on its variant. If the
/// condition is false, the variant is removed, together with the code generated
/// for it:
///
/// ```rust
/// # use crux_core::{macros::effect, render::RenderOperation};
/// # use crux_http::protocol::HttpRequest;
/// #[effect]
/// pub enum MyEffect {
///     Render(RenderOperation),
///     #[cfg(feature = "http")]
///     Http(HttpRequest),
/// }
/// ```
///
/// Generate the shell types with the same features as the core that the shell
/// uses. If a variant is removed, the variants after it have a different index
/// when they are serialized.
///
/// A `#[cfg]` inside `#[cfg_attr]` is not supported on a variant.
///
/// With `#[effect(facet_typegen)]`, at least one variant must stay in the build.
///
/// With `facet_typegen`, a variant can also have `#[typegen(group = "Name")]`.
/// The attribute puts the variant into a handler group of the generated shell
/// code (`<Name>Handler`), and changes nothing in Rust. The name must be in
/// upper camel case, and a variant can be in one group only. A nested effect
/// cannot be in a group, because it already has a handler of its own. The macro
/// removes the attribute from the enums that it emits. Without `facet_typegen`, the
/// attribute is a compile error, and so is an empty `#[typegen()]`. A
/// `#[typegen]` inside `#[cfg_attr]` is not supported.
///
/// # Nested effects
///
/// SPIKE: nested effects. A host app can hold a packaged child app. Put
/// `#[effect(nested(...))]` on a variant that holds the effect enum of the
/// child, not a `Request`. The requests of the child then go over the bridge
/// of the host. The attribute has these forms:
///
/// | Form | What it does |
/// | --- | --- |
/// | `nested(app = A)` | The variant must hold `<A as App>::Effect`. Type generation puts the effect, the `Event` and the `ViewModel` of `A` in a namespace with the name of the variant. |
/// | `nested(app = A, namespace = "N")` | The same, in the namespace `N`. |
/// | `nested` | Type generation puts only the effect of the child in a namespace with the name of the variant. |
/// | `nested(namespace = "N")` | The same, in the namespace `N`. |
///
/// With `app`, the child app does not need type generation attributes of its
/// own. If you leave out `app`, put the `Event` and the `ViewModel` of the
/// child in the namespace yourself, for example with a
/// `#[facet(fg::namespace = "N")]` on each field that holds them.
///
/// If a type of the child has its own `#[facet(fg::namespace = "...")]`, the
/// namespace of the variant must be the same. If it is not, type generation
/// gives an error. The types that the child effect, `Event` and `ViewModel`
/// refer to, and that have no namespace of their own, go in the same
/// namespace. Type generation gives each nested app, at every depth, its
/// namespace before it registers any type. So an operation of the host, or
/// of another nested app, can refer to a type of a nested app. A type with no
/// namespace that both the host and the child use is
/// an error in type generation, because a type can be in only one namespace.
///
/// With `app`, the `Event` and the `ViewModel` of the child can also be a
/// collection, such as `Vec<Item>`. Then the namespace goes to each struct or
/// enum in it (here `Item`). A type that holds no struct or enum, such as
/// `()`, doesn't need a namespace, and type generation leaves it as it is.
///
/// ```rust,ignore
/// #[effect(facet_typegen)]
/// pub enum Effect {
///     Render(RenderOperation),
///     /// Sign the user in. The types of the child go in `Account`.
///     #[effect(nested(app = account::App))]
///     Account(account::Effect),
/// }
/// ```
#[proc_macro_attribute]
pub fn effect(args: TokenStream, input: TokenStream) -> TokenStream {
    let args = parse_macro_input!(args as Option<Ident>);
    let input = parse_macro_input!(input as ItemEnum);
    effect::macro_impl::effect_impl(args, input).into()
}

/// Implements `crux_core::capability::Operation` for a struct, declaring what
/// the shell does with it.
///
/// Exactly one operation kind is required:
///
/// * `#[operation(notify)]` — the shell is told, and never answers.
///   `Operation::Output` is `()`, and the type also implements
///   `crux_core::operation::Notify`.
/// * `#[operation(request, output = T)]` — the shell answers exactly once with
///   a `T`. Also implements `crux_core::operation::Request`.
/// * `#[operation(stream, output = T)]` — the shell answers a sequence of `T`s.
///   Also implements `crux_core::operation::Stream`.
///
/// Sending an operation with the wrong `Command` constructor is then a compile
/// error.
///
/// ```rust
/// use crux_core::macros::Operation;
/// use facet::Facet;
/// use serde::{Deserialize, Serialize};
///
/// /// Told to the shell, never answered.
/// #[derive(Operation, Facet, Debug, Clone, Serialize, Deserialize)]
/// #[operation(notify)]
/// pub struct Publish(pub Vec<u8>);
///
/// /// Answered exactly once.
/// #[derive(Operation, Facet, Debug, Clone, Serialize, Deserialize)]
/// #[operation(request, output = GetResult)]
/// pub struct Get {
///     pub key: String,
/// }
///
/// /// Answered a sequence of times.
/// #[derive(Operation, Facet, Debug, Clone, Serialize, Deserialize)]
/// #[operation(stream, output = Vec<u8>)]
/// pub struct Subscribe;
///
/// #[derive(Facet, Debug, Clone, Serialize, Deserialize)]
/// #[repr(C)]
/// pub enum GetResult {
///     Ok(Vec<u8>),
///     Err(StoreError),
/// }
///
/// #[derive(Facet, Debug, Clone, Serialize, Deserialize)]
/// #[repr(C)]
/// pub enum StoreError {
///     NotFound,
/// }
/// ```
#[proc_macro_derive(Operation, attributes(operation))]
pub fn operation(input: TokenStream) -> TokenStream {
    operation::macro_impl::operation_impl(&parse_macro_input!(input)).into()
}

/// Deprecated: use the `effect` attribute macro instead.
#[proc_macro_derive(Capability)]
#[proc_macro_error]
pub fn capability(input: TokenStream) -> TokenStream {
    capability_impl(&parse_macro_input!(input)).into()
}

#[cfg(test)]
fn pretty_print(ts: &proc_macro2::TokenStream) -> String {
    let file = syn::parse_file(&ts.to_string()).unwrap();
    prettyplease::unparse(&file)
}

/// Names an event without inspecting its payload.
///
/// Enums use their variant names;
/// structs use their type name. Generic payloads need no additional trait bounds.
/// Required only when installing a Crux runtime observer.
#[proc_macro_derive(EventName)]
pub fn event_name(input: TokenStream) -> TokenStream {
    event_name::derive(&parse_macro_input!(input)).into()
}
