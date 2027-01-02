//! C#: an `OperationKind` enum and an `OperationKind` property on the effect record.
//!
//! The property goes inside the record: the emitter writes
//! `public abstract record Effect`, not `partial record`, so it cannot be
//! re-opened from outside the way a Swift or Kotlin extension can.

use facet_generate::generation::{
    GenerationError,
    code::{Code, code},
    csharp::code,
    plugin::EmitContext,
};

use super::{AppEffect, Item};
use crate::OperationKind;

/// Rejects a variant with a record called `OperationKind`. The record of the
/// variant is inside the effect record, which has a property with that name
/// (see [`accessor`]), and a record cannot have two members with one name.
pub(super) fn check(m: &AppEffect) -> Result<(), GenerationError> {
    let effect = &m.name.name;
    let clash = m.variants.iter().find(|variant| {
        code::variant_record_name(effect, &variant.name).as_str() == "OperationKind"
    });
    clash.map_or(Ok(()), |variant| {
        Err(GenerationError::Invalid(format!(
            "C#: variant `{}` of effect `{effect}` generates the record `OperationKind`, but the effect record has a generated property with that name. Rename the variant with `#[facet(rename = \"...\")]`.",
            variant.name
        )))
    })
}

pub(super) fn kind() -> Item {
    Item::class("OperationKind", OPERATION_KIND)
}

const OPERATION_KIND: Code = code! {
    /// <summary>
    /// How many times the shell is expected to resolve a request.
    /// </summary>
    public enum OperationKind
    {
        /// <summary>Never — the core is not waiting.</summary>
        Notify,
        /// <summary>Exactly once.</summary>
        Request,
        /// <summary>Any number of times, until the shell stops sending.</summary>
        Stream
    }
};

/// The `OperationKind` property of the effect record.
pub(super) fn accessor(m: &AppEffect, ctx: &EmitContext) -> Code {
    let ns = code::namespace_name(ctx.config.module_name());
    let effect = code::type_name(&m.name.name);
    let arms: Vec<Code> = m
        .variants
        .iter()
        .map(|variant| {
            let record = code::variant_record_name(&m.name.name, &variant.name);
            let kind = match variant.kind {
                Some(OperationKind::Notify) => code! { $ns.OperationKind.Notify },
                Some(OperationKind::Request) => code! { $ns.OperationKind.Request },
                Some(OperationKind::Stream) => code! { $ns.OperationKind.Stream },
                None => code! { null },
            };
            code! { $ns.$effect.$record => $kind, }
        })
        .collect();

    code! {
        /// <summary>
        /// How many times the shell resolves a request carrying this effect,
        /// or <c>null</c> when the operation leaves that to the call site.
        /// </summary>
        public $ns.OperationKind? OperationKind => this switch
        {
            $arms
            _ => null,
        };
    }
}
