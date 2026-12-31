//! Swift: an `OperationKind` enum and a computed `operationKind` property in an
//! extension on the effect.

use std::io;

use facet_generate::generation::{
    code::{Code, code},
    indent::IndentWrite,
    swift::code,
};

use super::Matched;
use crate::OperationKind;

pub(super) fn emit(w: &mut dyn IndentWrite, m: &Matched<'_>) -> io::Result<()> {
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
        /// How many times the shell is expected to resolve a request.
        public enum OperationKind: Hashable, Sendable {
            /// Never — the core is not waiting for an answer.
            case notify
            /// Exactly once.
            case request
            /// Any number of times, until the shell stops sending.
            case stream
        }
    }
}

fn accessor(m: &Matched<'_>) -> Code {
    let effect = code::type_name(m.name);
    let cases: Vec<Code> = m
        .variants
        .iter()
        .map(|variant| {
            let case = code::case_name(variant.name);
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
