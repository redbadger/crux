#![deny(clippy::pedantic)]

mod capability;
mod effect;
mod event;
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
#[proc_macro_attribute]
pub fn effect(args: TokenStream, input: TokenStream) -> TokenStream {
    let args = parse_macro_input!(args as Option<Ident>);
    let input = parse_macro_input!(input as ItemEnum);
    effect::macro_impl::effect_impl(args, input).into()
}

/// Derives `Facet`, `Serialize` and `Deserialize` on an event enum, and hides
/// each variant that you mark `#[event(internal)]` from the shell.
///
/// Use this macro on the `Event` type of an app that a shell drives through a
/// bridge. `internal` means that the shell never sends the event. Examples are
/// the result of a capability, and an output event that a package sends to its
/// host. The macro does these things:
///
/// * It adds `#[derive(Facet, Serialize, Deserialize)]` to the enum.
/// * It adds `#[repr(C)]` to the enum, unless the enum already has a `repr`.
/// * It replaces each `#[event(internal)]` with `#[serde(skip)]` and
///   `#[facet(skip)]`. The bridge then cannot deserialize the variant, and type
///   generation does not emit it.
/// * It marks each field of an internal variant `#[facet(opaque)]`. The field
///   type then does not need to implement `Facet`.
///
/// Put `#[event]` above the other `derive` attributes of the enum. Do not
/// also derive `Facet`, `Serialize` or `Deserialize`. The macro gives a
/// compile error if a `derive` below it names one of these traits. Other
/// `#[facet(..)]` and `#[serde(..)]` attributes on the enum stay as they are.
///
/// ```rust
/// use crux_core::macros::event;
///
/// /// The result of an operation. It does not implement `Facet` or `serde`.
/// #[derive(Debug)]
/// pub struct SaveResult(Result<(), String>);
///
/// #[event]
/// #[derive(Debug)]
/// pub enum Event {
///     Increment,
///     Decrement,
///     #[event(internal)]
///     Saved(SaveResult),
/// }
/// ```
///
/// If an app has more than one internal event, we recommend that you group them
/// in an enum of their own. Then only the variant that holds the group needs the
/// marker. The group does not need any derives or attributes for the shell, and
/// it can hold other groups.
///
/// ```rust
/// use crux_core::macros::event;
///
/// #[event]
/// pub enum Event {
///     Increment,
///     Decrement,
///     #[event(internal)]
///     Internal(InternalEvent),
/// }
///
/// pub enum InternalEvent {
///     Loaded(Option<Vec<u8>>),
///     Saved(Result<(), String>),
/// }
/// ```
#[proc_macro_attribute]
pub fn event(args: TokenStream, input: TokenStream) -> TokenStream {
    event::macro_impl::event_impl(&args.into(), input.into()).into()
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
