//! Swift: `EffectSink`, the `EffectHandler` protocol and `EffectDispatcher`.

use std::io;

use facet_generate::{
    generation::{
        CodeGeneratorConfig,
        bincode::swift::write_serialize_value,
        code::{Code, code},
        indent::IndentWrite,
        swift::{Swift, code, render_type},
    },
    reflection::format::{Format, Namespace},
};

use super::{
    super::{SWIFT_AVAILABILITY as AVAILABILITY, Variant, qualify_for_namespace},
    Matched,
};
use crate::OperationKind;

pub(super) fn emit(
    w: &mut dyn IndentWrite,
    m: &Matched<'_>,
    config: &CodeGeneratorConfig,
) -> io::Result<()> {
    let sink = sink();
    let serialize_helper = serialize_helper();
    let handler = handler(m, config);
    let default_render = m
        .render_variant()
        .map(|variant| default_render(variant, config));
    let dispatcher = dispatcher(m, config)?;

    code! {

        $sink

        $serialize_helper

        $handler

        $default_render

        $dispatcher
    }
    .write(w)
}

fn sink() -> Code {
    code! {
        /// Receives the items of a streaming effect.
        ///
        /// Every item sent is one resolution of the request that started the stream.
        public struct EffectSink<Item>: Sendable {
            private let _send: @Sendable (Item) -> Void

            public init(_ send: @escaping @Sendable (Item) -> Void) {
                self._send = send
            }

            /// Send one item back to the core.
            public func send(_ item: Item) {
                self._send(item)
            }
        }
    }
}

fn serialize_helper() -> Code {
    code! {
        /// Serializing an effect output cannot fail for any value the core can
        /// accept, so the dispatcher traps rather than making every handler
        /// method throw.
        private func serializeEffectOutput(_ body: (BincodeSerializer) throws -> Void) -> [UInt8] {
            let serializer = BincodeSerializer.init()
            try! body(serializer)
            return serializer.get_bytes()
        }
    }
}

fn handler(m: &Matched<'_>, config: &CodeGeneratorConfig) -> Code {
    let availability = Code::raw(AVAILABILITY);
    let effect = code::type_name(m.name);
    let methods: Vec<Code> = m.variants.iter().map(|v| method(v, config)).collect();

    code! {
        /// Handles every effect `«effect»` can carry.
        ///
        /// `EffectDispatcher` resolves each request for you, so there is no
        /// `resolve` to call at the wrong time or with the wrong bytes.
        $availability
        public protocol EffectHandler: Sendable {
            $methods
        }
    }
}

/// The method of `EffectHandler` for `variant`.
fn method(variant: &Variant<'_>, config: &CodeGeneratorConfig) -> Code {
    // `Core` handles the render operation, and its method has a doc of its
    // own, so only the other operations carry the operation's doc.
    let doc = (!variant.render).then(|| code::doc(variant.doc));
    let method = code::case_name(variant.name);
    let operation = code::render_type(variant.operation, config);

    match variant.kind {
        None => code! {
            $doc
            func $method(_ operation: $operation, requestId: UInt32, resolve: @escaping @Sendable ([UInt8]) -> Void)
        },
        Some(OperationKind::Stream) => {
            let output = output_type(variant, config);
            code! {
                $doc
                func $method(_ operation: $operation, into sink: EffectSink<$output>)
            }
        }
        Some(OperationKind::Request) => {
            let output = output_type(variant, config);
            code! {
                $doc
                func $method(_ operation: $operation) async -> $output
            }
        }
        Some(OperationKind::Notify) => code! {
            $doc
            func $method(_ operation: $operation)
        },
    }
}

/// The default implementation of the method for the render `variant`.
///
/// `Core` handles the render variant itself, so a handler written for it never
/// implements that method.
fn default_render(variant: &Variant<'_>, config: &CodeGeneratorConfig) -> Code {
    let availability = Code::raw(AVAILABILITY);
    let name = Code::raw(variant.name);
    let method = code::case_name(variant.name);
    let operation = code::render_type(variant.operation, config);

    code! {
        /// `Core` handles `«name»` itself, so this does nothing; implement it
        /// only if you drive `EffectDispatcher` yourself.
        $availability
        extension EffectHandler {
            public func $method(_ operation: $operation) {}
        }
    }
}

fn dispatcher(m: &Matched<'_>, config: &CodeGeneratorConfig) -> io::Result<Code> {
    let availability = Code::raw(AVAILABILITY);
    let effect = code::type_name(m.name);
    // A notification is never resolved, and Swift warns about an unused local.
    let let_resolve = m
        .variants
        .iter()
        .any(|v| v.kind != Some(OperationKind::Notify))
        .then(|| code! { let resolve = self.resolve });
    let cases = m
        .variants
        .iter()
        .map(|v| case(v, config))
        .collect::<io::Result<Vec<Code>>>()?;

    Ok(code! {
        /// Routes each request to an `EffectHandler` and resolves it for you:
        /// never for a notification, once for a request, once per item for a
        /// stream.
        $availability
        public struct EffectDispatcher: Sendable {
            private let handler: any EffectHandler
            private let resolve: @Sendable (UInt32, [UInt8]) -> Void

            public init(handler: any EffectHandler, resolve: @escaping @Sendable (UInt32, [UInt8]) -> Void) {
                self.handler = handler
                self.resolve = resolve
            }

            /// Route `effect`, the effect of the request `id`, to the `EffectHandler`.
            public func dispatch(_ effect: $effect, id: UInt32) {
                let handler = self.handler
                $let_resolve
                switch effect {
                $cases
                }
            }
        }
    })
}

/// The `dispatch(request)` entry point, as an extension of `EffectDispatcher`
/// in the module of `Request`.
pub(super) fn emit_dispatch_request(
    w: &mut dyn IndentWrite,
    namespace: &Namespace,
    config: &CodeGeneratorConfig,
) -> io::Result<()> {
    let availability = Code::raw(AVAILABILITY);
    let dispatcher = Code::raw(qualify_for_namespace::<Swift>(
        "EffectDispatcher",
        namespace,
        config,
        render_type,
    ));

    code! {

        $availability
        extension $dispatcher {
            /// Route `request` to the `EffectHandler`, and resolve it with its `id`.
            public func dispatch(_ request: Request) {
                dispatch(request.effect, id: request.id)
            }
        }
    }
    .write(w)
}

/// The `case` of the dispatcher for `variant`.
fn case(variant: &Variant<'_>, config: &CodeGeneratorConfig) -> io::Result<Code> {
    let case = code::case_name(variant.name);
    let call = call(variant, config)?;

    Ok(code! {
        case .$case(let operation):
            $call
    })
}

/// The call of the handler method for `variant`.
fn call(variant: &Variant<'_>, config: &CodeGeneratorConfig) -> io::Result<Code> {
    let method = code::case_name(variant.name);

    Ok(match variant.kind {
        None => code! {
            handler.$method(operation, requestId: id) { bytes in
                resolve(id, bytes)
            }
        },
        Some(OperationKind::Stream) => {
            let resolve = resolve("item", variant, config)?;
            code! {
                handler.$method(operation, into: EffectSink { item in
                    $resolve
                })
            }
        }
        Some(OperationKind::Request) if matches!(variant.output, Some(Format::Unit)) => {
            let resolve = resolve("()", variant, config)?;
            code! {
                Task {
                    await handler.$method(operation)
                    $resolve
                }
            }
        }
        Some(OperationKind::Request) => {
            let resolve = resolve("output", variant, config)?;
            code! {
                Task {
                    let output = await handler.$method(operation)
                    $resolve
                }
            }
        }
        Some(OperationKind::Notify) => code! { handler.$method(operation) },
    })
}

/// Resolves the request with the expression `value`, which gives the output of
/// `variant`.
fn resolve(value: &str, variant: &Variant<'_>, config: &CodeGeneratorConfig) -> io::Result<Code> {
    let serialize = variant
        .output
        .as_ref()
        .map(|output| Code::from_writer(|w| write_serialize_value(w, value, output, config)))
        .transpose()?;

    Ok(code! {
        resolve(id, serializeEffectOutput { serializer in
            $serialize
        })
    })
}

fn output_type(variant: &Variant<'_>, config: &CodeGeneratorConfig) -> Code {
    variant.output.as_ref().map_or_else(
        || Code::raw("Unit"),
        |format| code::render_type(format, config),
    )
}
