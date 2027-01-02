//! Swift: an `OperationKind` enum and a computed `operationKind` property in an
//! extension on the effect.

use facet_generate::generation::{
    code::{Code, code},
    swift::code,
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
    /// How many times the shell is expected to resolve a request.
    public enum OperationKind: Hashable, Sendable {
        /// Never — the core is not waiting for an answer.
        case notify
        /// Exactly once.
        case request
        /// Any number of times, until the shell stops sending.
        case stream
    }
};

fn accessor(m: &AppEffect) -> Code {
    let effect = code::type_name(&m.name.name);
    let cases: Vec<Code> = m
        .variants
        .iter()
        .map(|variant| {
            let case = code::case_name(&variant.name);
            let kind = match variant.kind {
                Some(OperationKind::Notify) => code! { .notify },
                Some(OperationKind::Request) => code! { .request },
                Some(OperationKind::Stream) => code! { .stream },
                None => code! { nil },
            };
            code! { case .$case: return $kind }
        })
        .collect();

    code! {
        extension $effect {
            /// How many times the shell resolves a request carrying this effect,
            /// or `nil` when the operation leaves that to the call site.
            public var operationKind: OperationKind? {
                switch self {
                $cases
                }
            }
        }
    }
}
