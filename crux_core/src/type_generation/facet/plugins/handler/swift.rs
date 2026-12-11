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
    reflection::format::{Format, Namespace, QualifiedTypeName},
};

use super::{
    super::{Member, SWIFT_AVAILABILITY as AVAILABILITY, Variant, qualify_for_namespace},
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
    let members = m.members();
    let handler = if members.is_empty() {
        handler(m, config)
    } else {
        refined_handler(m, &members, config)
    };
    let default_render = m
        .render_variant()
        .map(|variant| default_render(variant, config));
    let grouped = (!members.is_empty()).then(|| grouped_handler(&members, config));
    let dispatcher = dispatcher(m, config)?;

    code! {

        $sink

        $serialize_helper

        $handler

        $default_render

        $grouped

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

/// The handler API when the app puts its effects into groups: one protocol for
/// each group, and `EffectHandler`, which refines them all and declares the
/// methods of the variants in no group.
fn refined_handler(m: &Matched<'_>, members: &[Member<'_>], config: &CodeGeneratorConfig) -> Code {
    let availability = Code::raw(AVAILABILITY);
    let effect = code::type_name(m.name);
    let groups: Vec<Code> = members
        .iter()
        .map(|member| {
            let group = Code::raw(member.name);
            let handler = Code::raw(member.handler());
            let methods: Vec<Code> = member.variants.iter().map(|v| method(v, config)).collect();
            code! {
                /// Handles the effects of `«effect»` in the `«group»` group.
                $availability
                public protocol $handler: Sendable {
                    $methods
                }
            }
        })
        .collect();
    let handlers: Vec<Code> = members.iter().map(|m| Code::raw(m.handler())).collect();
    let methods: Vec<Code> = m.ungrouped().map(|v| method(v, config)).collect();

    code! {
        $(groups "\n\n")

        /// Handles every effect `«effect»` can carry.
        ///
        /// `EffectDispatcher` resolves each request for you, so there is no
        /// `resolve` to call at the wrong time or with the wrong bytes.
        ///
        /// The methods of each group are in the group protocols that this
        /// protocol refines. To hold one handler for each group, conform to
        /// `GroupedEffectHandler`.
        $availability
        public protocol EffectHandler: Sendable, $(handlers ", ") {
            $methods
        }
    }
}

/// `GroupedEffectHandler`, with one property for each group, and its
/// extension, which forwards each method of a group to that property.
///
/// It is a protocol, not a type. The app writes its own handler type that
/// conforms to it, holds the group handlers, and implements the other methods
/// itself.
fn grouped_handler(members: &[Member<'_>], config: &CodeGeneratorConfig) -> Code {
    let availability = Code::raw(AVAILABILITY);
    let properties: Vec<Code> = members
        .iter()
        .map(|member| {
            let property = property(member);
            let handler = Code::raw(member.handler());
            code! { $property: any $handler }
        })
        .collect();
    let example = properties.first();
    let requirements: Vec<Code> = properties
        .iter()
        .map(|property| code! { var $property { get } })
        .collect();
    let forwarders: Vec<Code> = members
        .iter()
        .flat_map(|member| member.variants.iter().map(|v| forwarder(member, v, config)))
        .collect();

    code! {
        /// An `EffectHandler` that holds one handler for each group. The
        /// extension forwards each method of a group to the handler of that
        /// group.
        ///
        /// Conform your handler type to this protocol. Give it one property for
        /// each group, with the protocol of the group as its type. For example:
        /// `let «example»`. Then implement the methods of the
        /// effects in no group.
        $availability
        public protocol GroupedEffectHandler: EffectHandler {
            $requirements
        }

        $availability
        extension GroupedEffectHandler {
            $(forwarders "\n\n")
        }
    }
}

/// The method for `variant` that calls the same method on the handler of its
/// group, `member`.
fn forwarder(member: &Member<'_>, variant: &Variant<'_>, config: &CodeGeneratorConfig) -> Code {
    let signature = signature(variant, config);
    let property = property(member);
    let method = code::case_name(variant.name);
    let call = match variant.kind {
        None => code! {
            self.$property.$method(operation, requestId: requestId, resolve: resolve)
        },
        Some(OperationKind::Stream) => code! { self.$property.$method(operation, into: sink) },
        Some(OperationKind::Request) => code! { await self.$property.$method(operation) },
        Some(OperationKind::Notify) => code! { self.$property.$method(operation) },
    };

    code! {
        public $signature {
            $call
        }
    }
}

/// The name of the property that holds the handler of `member`.
fn property(member: &Member<'_>) -> Code {
    code::field_name(&member.parameter())
}

/// The method of a handler protocol for `variant`.
fn method(variant: &Variant<'_>, config: &CodeGeneratorConfig) -> Code {
    if let Some(child) = variant.nested {
        return nested_handler(variant, child, config);
    }

    // `Core` handles the render operation, and its method has a doc of its
    // own, so only the other operations carry the operation's doc.
    let doc = (!variant.render).then(|| code::doc(variant.doc));
    let signature = signature(variant, config);

    code! {
        $doc
        $signature
    }
}

/// The signature of the handler method for `variant`.
fn signature(variant: &Variant<'_>, config: &CodeGeneratorConfig) -> Code {
    let method = code::case_name(variant.name);
    let operation = code::render_type(variant.operation, config);

    match variant.kind {
        None => code! {
            func $method(_ operation: $operation, requestId: UInt32, resolve: @escaping @Sendable ([UInt8]) -> Void)
        },
        Some(OperationKind::Stream) => {
            let output = output_type(variant, config);
            code! { func $method(_ operation: $operation, into sink: EffectSink<$output>) }
        }
        Some(OperationKind::Request) => {
            let output = output_type(variant, config);
            code! { func $method(_ operation: $operation) async -> $output }
        }
        Some(OperationKind::Notify) => code! { func $method(_ operation: $operation) },
    }
}

/// SPIKE: nested effects. The property of `EffectHandler` for a nested
/// `variant`: the handler of the `child` effect, from the child's module. It
/// carries the doc comment of the variant, if the variant has one.
fn nested_handler(
    variant: &Variant<'_>,
    child: &QualifiedTypeName,
    config: &CodeGeneratorConfig,
) -> Code {
    let property = code::case_name(variant.name);
    let effect = code::render_type(variant.operation, config);
    let handler = Code::raw(qualify_for_namespace::<Swift>(
        "EffectHandler",
        &child.namespace,
        config,
        render_type,
    ));
    let doc = if variant.doc.is_empty() {
        code! {
            /// The handler for the effects of the nested `«effect»`.
        }
    } else {
        code::doc(variant.doc)
    };

    code! {
        $doc
        var $property: any $handler { get }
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
    if let Some(child) = variant.nested {
        // SPIKE: nested effects. The dispatcher of the child, from the child's
        // module, routes the child effect with the same id.
        let dispatcher = Code::raw(qualify_for_namespace::<Swift>(
            "EffectDispatcher",
            &child.namespace,
            config,
            render_type,
        ));
        return Ok(code! {
            case .$case(let effect):
                $dispatcher(handler: handler.$case, resolve: resolve).dispatch(effect, id: id)
        });
    }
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
