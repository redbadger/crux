//! C#: an `OperationKind` enum and an `OperationKind` property on the effect record.
//!
//! The property goes inside the record: the emitter writes
//! `public abstract record Effect`, not `partial record`, so it cannot be
//! re-opened from outside the way a Swift or Kotlin extension can.

use std::io;

use facet_generate::generation::{
    csharp::{namespace_name, type_name, variant_record_name},
    indent::IndentWrite,
    plugin::EmitContext,
};
use serde::Serialize;

use super::{Case, Matched};
use crate::{OperationKind, type_generation::facet::plugins::template::write_template};

pub(super) fn emit_enum(w: &mut dyn IndentWrite, m: &Matched<'_>) -> io::Result<()> {
    if !m.primary {
        return Ok(());
    }
    write_template(
        w,
        "operation_kind/csharp_enum.j2",
        include_str!("csharp_enum.j2"),
        &(),
    )
}

#[derive(Serialize)]
struct AccessorContext {
    namespace: String,
    effect: String,
    cases: Vec<Case>,
}

pub(super) fn emit_accessor(
    w: &mut dyn IndentWrite,
    m: &Matched<'_>,
    ctx: &EmitContext,
) -> io::Result<()> {
    let namespace = namespace_name(ctx.config.module_name());
    let cases = m
        .variants
        .iter()
        .map(|variant| Case {
            name: variant_record_name(m.name, variant.name),
            kind: match variant.kind {
                Some(OperationKind::Notify) => format!("{namespace}.OperationKind.Notify"),
                Some(OperationKind::Request) => format!("{namespace}.OperationKind.Request"),
                Some(OperationKind::Stream) => format!("{namespace}.OperationKind.Stream"),
                None => "null".to_string(),
            },
        })
        .collect();
    write_template(
        w,
        "operation_kind/csharp_accessor.j2",
        include_str!("csharp_accessor.j2"),
        &AccessorContext {
            effect: type_name(m.name),
            cases,
            namespace,
        },
    )
}
