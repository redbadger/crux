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
    // SPIKE: nested effects. Each namespace with an effect declares its own
    // `OperationKind` (#713), because the accessor of each effect refers to it.
    let kind = m.first_in_namespace.then(kind);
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
            if variant.nested.is_some() {
                // The child's `OperationKind` is a different type, declared in the
                // child's module, so it is converted case by case.
                return code! {
                    case .$case(let effect):
                        switch effect.operationKind {
                        case .notify?: return .notify
                        case .request?: return .request
                        case .stream?: return .stream
                        case nil: return nil
                        }
                };
            }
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
