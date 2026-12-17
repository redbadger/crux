//! TypeScript: an `OperationKind` string union and a free function that reads it
//! off an effect.
//!
//! The union that facet-generate emits for an enum already discriminates on
//! `kind`, so the accessor is a function rather than a property.

use std::io;

use facet_generate::generation::{
    indent::{self, IndentWrite},
    plugin::EmitContext,
    typescript::write_doc,
};

use super::Matched;
use crate::type_generation::facet::plugins::lower_camel;

pub(super) fn emit(w: &mut dyn IndentWrite, m: &Matched<'_>, _ctx: &EmitContext) -> io::Result<()> {
    if m.primary {
        emit_kind(w)?;
    }
    emit_accessor(w, m)
}

fn emit_kind(w: &mut dyn IndentWrite) -> io::Result<()> {
    writeln!(w)?;
    write_doc(
        w,
        &[
            "How many times the shell is expected to resolve a request:",
            "`notify` never, `request` exactly once, `stream` any number of times.",
        ],
    )?;
    writeln!(
        w,
        r#"export type OperationKind = "notify" | "request" | "stream";"#
    )?;

    Ok(())
}

fn emit_accessor(w: &mut dyn IndentWrite, m: &Matched<'_>) -> io::Result<()> {
    let effect = m.name;
    let function = format!("{}OperationKind", lower_camel(effect));

    writeln!(w)?;
    write_doc(
        w,
        &[
            "How many times the shell resolves a request carrying this effect,",
            "or `undefined` when the operation leaves that to the call site.",
        ],
    )?;
    write!(
        w,
        "export function {function}(effect: {effect}): OperationKind | undefined "
    )?;
    indent::block(w, |w| {
        write!(w, "switch (effect.kind) ")?;
        indent::block(w, |w| {
            for variant in &m.variants {
                let name = variant.name;
                let kind = match variant.kind {
                    Some(crate::OperationKind::Notify) => r#""notify""#,
                    Some(crate::OperationKind::Request) => r#""request""#,
                    Some(crate::OperationKind::Stream) => r#""stream""#,
                    None => "undefined",
                };
                writeln!(w, r#"case "{name}": return {kind};"#)?;
            }
            writeln!(w, "default: return undefined;")
        })
    })
}
