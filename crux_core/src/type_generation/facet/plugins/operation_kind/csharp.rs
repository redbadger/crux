//! C#: an `OperationKind` enum and an `OperationKind` property on the effect record.
//!
//! The property goes inside the record: the emitter writes
//! `public abstract record Effect`, not `partial record`, so it cannot be
//! re-opened from outside the way a Swift or Kotlin extension can.

use std::io;

use facet_generate::generation::{
    code::{Code, code},
    csharp::code,
    indent::IndentWrite,
    plugin::EmitContext,
};

use super::Matched;
use crate::OperationKind;

pub(super) fn emit_enum(w: &mut dyn IndentWrite, m: &Matched<'_>) -> io::Result<()> {
    if !m.primary {
        return Ok(());
    }

    code! {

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
    }
    .write(w)
}

pub(super) fn emit_accessor(
    w: &mut dyn IndentWrite,
    m: &Matched<'_>,
    ctx: &EmitContext,
) -> io::Result<()> {
    let ns = code::namespace_name(ctx.config.module_name());
    let effect = code::type_name(m.name);
    let arms: Vec<Code> = m
        .variants
        .iter()
        .map(|variant| {
            let record = code::variant_record_name(m.name, variant.name);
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
    .write(w)
}
