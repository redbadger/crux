//! Swift: an `OperationKind` enum and a computed `operationKind` property in an
//! extension on the effect.

use std::io;

use facet_generate::generation::{
    indent::{self, IndentWrite},
    swift::{case_name, write_doc},
};

use super::Matched;

pub(super) fn emit(w: &mut dyn IndentWrite, m: &Matched<'_>) -> io::Result<()> {
    // SPIKE: nested effects. Each namespace with an effect declares its own
    // `OperationKind` (#713), because the accessor of each effect refers to it.
    if m.first_in_namespace {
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
                    if variant.nested.is_some() {
                        // The child's `OperationKind` is a different type, declared in the
                        // child's module, so it is converted case by case.
                        indent::case(w, format_args!(".{case}(let effect)"), |w| {
                            write!(w, "switch effect.operationKind ")?;
                            indent::switch(w, |w| {
                                writeln!(w, "case .notify?: return .notify")?;
                                writeln!(w, "case .request?: return .request")?;
                                writeln!(w, "case .stream?: return .stream")?;
                                writeln!(w, "case nil: return nil")
                            })
                        })?;
                        continue;
                    }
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
