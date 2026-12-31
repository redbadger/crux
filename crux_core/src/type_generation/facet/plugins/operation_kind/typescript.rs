//! TypeScript: an `OperationKind` string union and a free function that reads it
//! off an effect.
//!
//! The union that facet-generate emits for an enum already discriminates on
//! `kind`, so the accessor is a function rather than a property.

use std::io;

use facet_generate::generation::{
    code::{Code, code},
    indent::IndentWrite,
    plugin::EmitContext,
    typescript::code,
};

use super::Matched;
use crate::{OperationKind, type_generation::facet::plugins::lower_camel};

pub(super) fn emit(w: &mut dyn IndentWrite, m: &Matched<'_>, _ctx: &EmitContext) -> io::Result<()> {
    let kind = m.primary.then(kind);
    let accessor = accessor(m);

    code! {

        $kind

        $accessor
    }
    .write(w)
}

fn kind() -> Code {
    code! {
        /**
         * How many times the shell is expected to resolve a request:
         * `notify` never, `request` exactly once, `stream` any number of times.
         */
        export type OperationKind = "notify" | "request" | "stream";
    }
}

fn accessor(m: &Matched<'_>) -> Code {
    let effect = code::type_name(m.name);
    let prefix = Code::raw(lower_camel(m.name));
    let cases: Vec<Code> = m
        .variants
        .iter()
        .map(|variant| {
            let name = code::string_literal(variant.name);
            let kind = match variant.kind {
                Some(OperationKind::Notify) => code::string_literal("notify"),
                Some(OperationKind::Request) => code::string_literal("request"),
                Some(OperationKind::Stream) => code::string_literal("stream"),
                None => code! { undefined },
            };
            code! { case $name: return $kind; }
        })
        .collect();

    code! {
        /**
         * How many times the shell resolves a request carrying this effect,
         * or `undefined` when the operation leaves that to the call site.
         */
        export function $(prefix)OperationKind(effect: $effect): OperationKind | undefined {
            switch (effect.kind) {
                $cases
                default: return undefined;
            }
        }
    }
}
