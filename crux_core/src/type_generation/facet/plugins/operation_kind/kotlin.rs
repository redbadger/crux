//! Kotlin: an `OperationKind` enum class and an `operationKind` extension property
//! on the effect.

use facet_generate::generation::{
    code::{Code, code},
    kotlin::code,
};

use super::{AppEffect, Item};
use crate::OperationKind;

pub(super) fn items(m: &AppEffect) -> Vec<Item> {
    vec![
        Item::class("OperationKind", OPERATION_KIND),
        Item::extension(code::type_name(&m.name.name).as_str(), accessor(m)),
    ]
}

const OPERATION_KIND: Code = code! {
    /** How many times the shell is expected to resolve a request. */
    enum class OperationKind {
        /** Never — the core is not waiting for an answer. */
        NOTIFY,
        /** Exactly once. */
        REQUEST,
        /** Any number of times, until the shell stops sending. */
        STREAM,
    }
};

fn accessor(m: &AppEffect) -> Code {
    let effect = code::type_name(&m.name.name);
    let arms: Vec<Code> = m
        .variants
        .iter()
        .map(|variant| {
            let class = code::variant_class_name(&m.name.name, &variant.name);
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
