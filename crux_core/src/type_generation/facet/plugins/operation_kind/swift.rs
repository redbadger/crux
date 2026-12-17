//! Swift: an `OperationKind` enum and a computed `operationKind` property in an
//! extension on the effect.

use std::io;

use facet_generate::generation::{
    indent::{self, IndentWrite},
    swift::{case_name, write_doc},
};

use super::Matched;

pub(super) fn emit(w: &mut dyn IndentWrite, m: &Matched<'_>) -> io::Result<()> {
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
    write!(w, "public enum OperationKind: Hashable, Sendable ")?;
    indent::block(w, |w| {
        write_doc(w, &["Never — the core is not waiting for an answer."])?;
        writeln!(w, "case notify")?;
        write_doc(w, &["Exactly once."])?;
        writeln!(w, "case request")?;
        write_doc(w, &["Any number of times, until the shell stops sending."])?;
        writeln!(w, "case stream")
    })
}

fn emit_accessor(w: &mut dyn IndentWrite, m: &Matched<'_>) -> io::Result<()> {
    writeln!(w)?;
    write!(w, "extension {} ", m.name)?;
    indent::block(w, |w| {
        write_doc(
            w,
            &[
                "How many times the shell resolves a request carrying this effect,",
                "or `nil` when the operation leaves that to the call site.",
            ],
        )?;
        write!(w, "public var operationKind: OperationKind? ")?;
        indent::block(w, |w| {
            write!(w, "switch self ")?;
            indent::switch(w, |w| {
                for variant in &m.variants {
                    let case = case_name(variant.name);
                    let kind = match variant.kind {
                        Some(crate::OperationKind::Notify) => ".notify",
                        Some(crate::OperationKind::Request) => ".request",
                        Some(crate::OperationKind::Stream) => ".stream",
                        None => "nil",
                    };
                    writeln!(w, "case .{case}: return {kind}")?;
                }
                Ok(())
            })
        })
    })
}
