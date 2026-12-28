//! Kotlin: an `OperationKind` enum class and an `operationKind` extension property
//! on the effect.

use std::io;

use facet_generate::generation::{
    indent::{self, IndentWrite},
    kotlin::{nested_variant_class_name, write_doc},
    plugin::EmitContext,
};

use super::Matched;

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
        &["How many times the shell is expected to resolve a request."],
    )?;
    write!(w, "enum class OperationKind ")?;
    indent::block(w, |w| {
        write_doc(w, &["Never — the core is not waiting for an answer."])?;
        writeln!(w, "NOTIFY,")?;
        write_doc(w, &["Exactly once."])?;
        writeln!(w, "REQUEST,")?;
        write_doc(w, &["Any number of times, until the shell stops sending."])?;
        writeln!(w, "STREAM,")
    })
}

fn emit_accessor(w: &mut dyn IndentWrite, m: &Matched<'_>) -> io::Result<()> {
    let effect = m.name;

    writeln!(w)?;
    write_doc(
        w,
        &[
            "How many times the shell resolves a request carrying this effect,",
            "or `null` when the operation leaves that to the call site.",
        ],
    )?;
    writeln!(w, "val {effect}.operationKind: OperationKind?")?;
    indent::indent(w, |w| {
        write!(w, "get() = when (this) ")?;
        indent::block(w, |w| {
            for variant in &m.variants {
                let class = nested_variant_class_name(m.name, variant.name);
                let kind = match variant.kind {
                    Some(crate::OperationKind::Notify) => "OperationKind.NOTIFY",
                    Some(crate::OperationKind::Request) => "OperationKind.REQUEST",
                    Some(crate::OperationKind::Stream) => "OperationKind.STREAM",
                    None => "null",
                };
                writeln!(w, "is {effect}.{class} -> {kind}")?;
            }
            Ok(())
        })
    })
}
