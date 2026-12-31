use serde::Serialize;

use crate::{
    OperationKind,
    bridge::{FfiFormat, ResolveSerialized},
};

/// Implemented automatically with the effect macro from `crux_macros`.
/// Exposes runtime information about the request carried by an effect.
///
/// You should annotate your type with `#[effect]` to implement this trait.
// used in docs/internals/bridge.md
// ANCHOR: effect
pub trait Effect: Send + 'static {
    /// Every name that [`name`](Self::name) can return, in declaration order.
    ///
    /// SPIKE: nested effects. A host effect reads the names of its child effects
    /// here, to make a path from each of them. The default is empty, so that a
    /// hand-written implementation compiles. If such an effect is nested, its
    /// requests have the name of the host's variant only.
    const NAMES: &'static [&'static str] = &[];

    /// The app-defined effect variant name, used as its observability label.
    /// The effect macro returns the variant's Rust identifier.
    ///
    /// SPIKE: nested effects. For a request of a nested effect, the name is the
    /// path of the variants that hold the request, for example `Account.Render`.
    fn name(&self) -> &'static str;

    /// How many times the effect's request currently expects to be resolved.
    ///
    /// Read this before resolving: an answered one-shot handle reports
    /// [`OperationKind::Notify`].
    fn kind(&self) -> OperationKind;
}
// ANCHOR_END: effect

/// Implemented automatically with the effect macro from `crux_macros`.
///
/// This is used by the [`Bridge`](crate::bridge::Bridge) to serialize effects going across the
/// FFI boundary. If you don't need serialization and FFI, use [`Effect`].
///
/// You should annotate your type with `#[effect(facet_typegen)]` to implement this trait.
// used in docs/internals/bridge.md
// ANCHOR: effect_typegen
pub trait EffectFFI: Effect {
    /// Ffi is an enum with variants corresponding to the Effect variants
    /// but instead of carrying a `Request<Op>` they carry the `Op` directly
    type Ffi: Serialize;

    /// How many variants the effect enum has in the source. Variants removed by
    /// `#[cfg]` are counted too.
    ///
    /// The [`Bridge`](crate::bridge::Bridge) uses it to reject a request id
    /// naming a variant that does not exist. The default pairs with the
    /// default [`variant_index`](Self::variant_index): one variant, index
    /// zero.
    const VARIANT_COUNT: u16 = 1;

    /// Which variant of the effect enum this is, counting from zero in
    /// declaration order.
    ///
    /// The [`Bridge`](crate::bridge::Bridge) puts it in the request id, so
    /// that a resolve coming back names the effect it belongs to. The default
    /// reports every effect as variant zero, so that a hand-written
    /// implementation keeps compiling; its ids simply carry no useful effect
    /// index.
    fn variant_index(&self) -> u8 {
        0
    }

    /// The name of the variant at `index`, counting from zero in declaration
    /// order, or `None` where the implementation does not know it.
    ///
    /// A request id carries only the index, so this is how the
    /// [`Bridge`](crate::bridge::Bridge) names the effect a bad id refers to.
    /// It is used only to make errors readable. The default knows no names, so
    /// a hand-written implementation keeps compiling and its errors go on
    /// numbering the variants.
    ///
    /// SPIKE: nested effects. The name is the same as the one from
    /// [`name`](Effect::name), so for a nested effect it is a path.
    #[must_use]
    fn variant_name(index: u8) -> Option<&'static str> {
        let _ = index;
        None
    }

    /// Converts the `Effect` into its FFI counterpart and returns it alongside
    /// a deserializing version of the resolve callback for the request that the
    /// original `Effect` was carrying.
    ///
    /// You should not need to call this method directly. It is called by
    /// the [`Bridge`](crate::bridge::Bridge)
    fn serialize<T: FfiFormat>(self) -> (Self::Ffi, ResolveSerialized<T>);
}
// ANCHOR_END: effect_typegen
