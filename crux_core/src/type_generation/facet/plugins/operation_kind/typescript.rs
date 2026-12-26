//! TypeScript: an `OperationKind` string union and a free function that reads it
//! off an effect.
//!
//! The union that facet-generate emits for an enum already discriminates on
//! `kind`, so the accessor is a function rather than a property.

use std::io;

use facet_generate::generation::{indent::IndentWrite, plugin::EmitContext};
use serde::Serialize;

use super::{Case, Matched};
use crate::{
    OperationKind,
    type_generation::facet::plugins::{lower_camel, template::write_template},
};

#[derive(Serialize)]
struct Context<'a> {
    /// Whether to write the `OperationKind` union before the accessor.
    with_enum: bool,
    effect: &'a str,
    /// The name of the accessor.
    function: String,
    cases: Vec<Case>,
}

pub(super) fn emit(w: &mut dyn IndentWrite, m: &Matched<'_>, _ctx: &EmitContext) -> io::Result<()> {
    let cases = m.variants.iter().map(|variant| Case {
        name: variant.name.to_string(),
        kind: match variant.kind {
            Some(OperationKind::Notify) => r#""notify""#,
            Some(OperationKind::Request) => r#""request""#,
            Some(OperationKind::Stream) => r#""stream""#,
            None => "undefined",
        }
        .to_string(),
    });
    write_template(
        w,
        "operation_kind/typescript.j2",
        include_str!("typescript.j2"),
        &Context {
            with_enum: m.primary,
            effect: m.name,
            function: format!("{}OperationKind", lower_camel(m.name)),
            cases: cases.collect(),
        },
    )
}
