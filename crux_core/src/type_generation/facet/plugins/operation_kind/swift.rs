//! Swift: an `OperationKind` enum and a computed `operationKind` property in an
//! extension on the effect.

use std::io;

use askama::Template;
use facet_generate::generation::{indent::IndentWrite, swift::case_name};

use super::{Case, Matched};
use crate::{OperationKind, type_generation::facet::plugins::template::write_template};

#[derive(Template)]
#[template(path = "operation_kind/swift.j2")]
struct SwiftTemplate<'a> {
    /// Whether to write the `OperationKind` enum before the accessor.
    with_enum: bool,
    effect: &'a str,
    cases: Vec<Case>,
}

pub(super) fn emit(w: &mut dyn IndentWrite, m: &Matched<'_>) -> io::Result<()> {
    let cases = m.variants.iter().map(|variant| Case {
        name: case_name(variant.name),
        kind: match variant.kind {
            Some(OperationKind::Notify) => ".notify",
            Some(OperationKind::Request) => ".request",
            Some(OperationKind::Stream) => ".stream",
            None => "nil",
        }
        .to_string(),
    });
    write_template(
        w,
        &SwiftTemplate {
            with_enum: m.primary,
            effect: m.name,
            cases: cases.collect(),
        },
    )
}
