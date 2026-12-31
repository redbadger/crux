//! Kotlin: an `OperationKind` enum class and an `operationKind` extension property
//! on the effect.

use std::io;

use facet_generate::generation::{
    code::{Code, code},
    indent::IndentWrite,
    kotlin::code,
    plugin::EmitContext,
};

use super::Matched;
use crate::OperationKind;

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
        /** How many times the shell is expected to resolve a request. */
        enum class OperationKind {
            /** Never — the core is not waiting for an answer. */
            NOTIFY,
            /** Exactly once. */
            REQUEST,
            /** Any number of times, until the shell stops sending. */
            STREAM,
        }
    }
}

fn accessor(m: &Matched<'_>) -> Code {
    let effect = code::type_name(m.name);
    let arms: Vec<Code> = m
        .variants
        .iter()
        .map(|variant| {
            let class = code::nested_variant_class_name(m.name, variant.name);
            let kind = match variant.kind {
                Some(OperationKind::Notify) => code! { OperationKind.NOTIFY },
                Some(OperationKind::Request) => code! { OperationKind.REQUEST },
                Some(OperationKind::Stream) => code! { OperationKind.STREAM },
                None => code! { null },
            };
            code! { is $effect.$class -> $kind }
        })
        .collect();

    code! {
        /**
         * How many times the shell resolves a request carrying this effect,
         * or `null` when the operation leaves that to the call site.
         */
        val $effect.operationKind: OperationKind?
            get() = when (this) {
                $arms
            }
    }
}
