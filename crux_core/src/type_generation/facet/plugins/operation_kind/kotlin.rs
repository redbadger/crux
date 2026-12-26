//! Kotlin: an `OperationKind` enum class and an `operationKind` extension property
//! on the effect.

use std::io;

use facet_generate::generation::{
    indent::IndentWrite, kotlin::nested_variant_class_name, plugin::EmitContext,
};
use serde::Serialize;

use super::{Case, Matched};
use crate::{OperationKind, type_generation::facet::plugins::template::write_template};

#[derive(Serialize)]
struct Context<'a> {
    /// Whether to write the `OperationKind` enum class before the accessor.
    with_enum: bool,
    effect: &'a str,
    cases: Vec<Case>,
}

pub(super) fn emit(w: &mut dyn IndentWrite, m: &Matched<'_>, _ctx: &EmitContext) -> io::Result<()> {
    let cases = m.variants.iter().map(|variant| Case {
        name: nested_variant_class_name(m.name, variant.name),
        kind: match variant.kind {
            Some(OperationKind::Notify) => "OperationKind.NOTIFY",
            Some(OperationKind::Request) => "OperationKind.REQUEST",
            Some(OperationKind::Stream) => "OperationKind.STREAM",
            None => "null",
        }
        .to_string(),
    });
    write_template(
        w,
        "operation_kind/kotlin.j2",
        include_str!("kotlin.j2"),
        &Context {
            with_enum: m.primary,
            effect: m.name,
            cases: cases.collect(),
        },
    )
}
