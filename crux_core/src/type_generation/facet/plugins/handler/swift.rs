//! Swift: `EffectSink`, the `EffectHandler` protocol and `EffectDispatcher`.

use facet_generate::{
    generation::{
        CodeGeneratorConfig,
        bincode::swift::serialize_value,
        code::{Code, code},
        plugin::Item,
        swift::{Swift, code},
    },
    reflection::format::{Format, Namespace},
};

use super::{
    super::{Member, SWIFT_AVAILABILITY, Variant, qualify_for_namespace},
    AppEffect,
};
use crate::OperationKind;

/// The handler API. `m` refers to each type as `config`'s module does.
pub(super) fn items(m: &AppEffect, config: &CodeGeneratorConfig) -> Vec<Item> {
    let members = m.members();
    let mut items = vec![
        Item::class("EffectSink", EFFECT_SINK),
        Item::function("serializeEffectOutput", SERIALIZE_EFFECT_OUTPUT),
    ];
    if members.is_empty() {
        items.push(Item::interface("EffectHandler", handler(m, config)));
    } else {
        items.extend(members.iter().map(|member| {
            Item::interface(member.handler(), group_handler(m, member, config))
                .origin(member.origin())
        }));
        items.push(Item::interface(
            "EffectHandler",
            refined_handler(m, &members, config),
        ));
    }
    if let Some(variant) = m.render_variant() {
        items.push(Item::extension(
            "EffectHandler",
            default_render(variant, config),
        ));
    }
    if !members.is_empty() {
        items.push(Item::interface(
            "GroupedEffectHandler",
            grouped_handler(&members, config),
        ));
    }
    items.push(Item::class("EffectDispatcher", dispatcher(m, config)));
    items
}

const EFFECT_SINK: Code = code! {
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
};

const SERIALIZE_EFFECT_OUTPUT: Code = code! {
    /// Serializing an effect output cannot fail for any value the core can
    /// accept, so the dispatcher traps rather than making every handler
    /// method throw.
    private func serializeEffectOutput(_ body: (BincodeSerializer) throws -> Void) -> [UInt8] {
        let serializer = BincodeSerializer.init()
        try! body(serializer)
        return serializer.get_bytes()
    }
};

fn handler(m: &AppEffect, config: &CodeGeneratorConfig) -> Code {
    let effect = code::type_name(&m.name.name);
    let methods: Vec<Code> = m.variants.iter().map(|v| method(v, config)).collect();

    code! {
        /// Handles every effect `«effect»` can carry.
        ///
        /// `EffectDispatcher` resolves each request for you, so there is no
        /// `resolve` to call at the wrong time or with the wrong bytes.
        $SWIFT_AVAILABILITY
        public protocol EffectHandler: Sendable {
            $methods
        }
    }
}

/// The protocol of the group `member`.
fn group_handler(m: &AppEffect, member: &Member<'_>, config: &CodeGeneratorConfig) -> Code {
    let effect = code::type_name(&m.name.name);
    let group = Code::raw(member.name);
    let handler = Code::raw(member.handler());
    let methods: Vec<Code> = member.variants.iter().map(|v| method(v, config)).collect();

    code! {
        /// Handles the effects of `«effect»` in the `«group»` group.
        $SWIFT_AVAILABILITY
        public protocol $handler: Sendable {
            $methods
        }
    }
}

/// `EffectHandler` when the app puts its effects into groups. It refines the
/// protocol of each group, and declares the methods of the variants in no
/// group.
fn refined_handler(m: &AppEffect, members: &[Member<'_>], config: &CodeGeneratorConfig) -> Code {
    let effect = code::type_name(&m.name.name);
    let handlers: Vec<Code> = members.iter().map(|m| Code::raw(m.handler())).collect();
    let methods: Vec<Code> = m.ungrouped().map(|v| method(v, config)).collect();

    code! {
        /// Handles every effect `«effect»` can carry.
        ///
        /// `EffectDispatcher` resolves each request for you, so there is no
        /// `resolve` to call at the wrong time or with the wrong bytes.
        ///
        /// The methods of each group are in the group protocols that this
        /// protocol refines. To hold one handler for each group, conform to
        /// `GroupedEffectHandler`.
        $SWIFT_AVAILABILITY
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
        $SWIFT_AVAILABILITY
        public protocol GroupedEffectHandler: EffectHandler {
            $requirements
        }

        $SWIFT_AVAILABILITY
        extension GroupedEffectHandler {
            $(forwarders "\n\n")
        }
    }
}

/// The method for `variant` that calls the same method on the handler of its
/// group, `member`.
fn forwarder(member: &Member<'_>, variant: &Variant, config: &CodeGeneratorConfig) -> Code {
    let signature = signature(variant, config);
    let property = property(member);
    let method = code::case_name(&variant.name);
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
fn method(variant: &Variant, config: &CodeGeneratorConfig) -> Code {
    // `Core` handles the render operation, and its method has a doc of its
    // own, so only the other operations carry the operation's doc.
    let doc = (!variant.render).then(|| code::doc(&variant.doc));
    let signature = signature(variant, config);

    code! {
        $doc
        $signature
    }
}

/// The signature of the handler method for `variant`.
fn signature(variant: &Variant, config: &CodeGeneratorConfig) -> Code {
    let method = code::case_name(&variant.name);
    let operation = code::render_type(&variant.operation, config);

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

/// The default implementation of the method for the render `variant`.
///
/// `Core` handles the render variant itself, so a handler written for it never
/// implements that method.
fn default_render(variant: &Variant, config: &CodeGeneratorConfig) -> Code {
    let name = Code::raw(&variant.name);
    let method = code::case_name(&variant.name);
    let operation = code::render_type(&variant.operation, config);

    code! {
        /// `Core` handles `«name»` itself, so this does nothing; implement it
        /// only if you drive `EffectDispatcher` yourself.
        $SWIFT_AVAILABILITY
        extension EffectHandler {
            public func $method(_ operation: $operation) {}
        }
    }
}

fn dispatcher(m: &AppEffect, config: &CodeGeneratorConfig) -> Code {
    let effect = code::type_name(&m.name.name);
    // A notification is never resolved, and Swift warns about an unused local.
    let let_resolve = m
        .variants
        .iter()
        .any(|v| v.kind != Some(OperationKind::Notify))
        .then(|| code! { let resolve = self.resolve });
    let cases: Vec<Code> = m.variants.iter().map(|v| case(v, config)).collect();

    code! {
        /// Routes each request to an `EffectHandler` and resolves it for you:
        /// never for a notification, once for a request, once per item for a
        /// stream.
        $SWIFT_AVAILABILITY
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
    }
}

/// The `dispatch(request)` entry point, as an extension of `EffectDispatcher`
/// in the module of `Request`.
pub(super) fn dispatch_request(namespace: &Namespace, config: &CodeGeneratorConfig) -> Item {
    let dispatcher =
        qualify_for_namespace::<Swift>("EffectDispatcher", namespace, config, code::render_type);

    let code = code! {
        $SWIFT_AVAILABILITY
        extension $dispatcher {
            /// Route `request` to the `EffectHandler`, and resolve it with its `id`.
            public func dispatch(_ request: Request) {
                dispatch(request.effect, id: request.id)
            }
        }
    };
    Item::extension("EffectDispatcher", code)
}

/// The `case` of the dispatcher for `variant`.
fn case(variant: &Variant, config: &CodeGeneratorConfig) -> Code {
    let case = code::case_name(&variant.name);
    let call = call(variant, config);

    code! {
        case .$case(let operation):
            $call
    }
}

/// The call of the handler method for `variant`.
fn call(variant: &Variant, config: &CodeGeneratorConfig) -> Code {
    let method = code::case_name(&variant.name);

    match variant.kind {
        None => code! {
            handler.$method(operation, requestId: id) { bytes in
                resolve(id, bytes)
            }
        },
        Some(OperationKind::Stream) => {
            let resolve = resolve(&code! { item }, variant, config);
            code! {
                handler.$method(operation, into: EffectSink { item in
                    $resolve
                })
            }
        }
        Some(OperationKind::Request) if matches!(variant.output, Some(Format::Unit)) => {
            let resolve = resolve(&code! { () }, variant, config);
            code! {
                Task {
                    await handler.$method(operation)
                    $resolve
                }
            }
        }
        Some(OperationKind::Request) => {
            let resolve = resolve(&code! { output }, variant, config);
            code! {
                Task {
                    let output = await handler.$method(operation)
                    $resolve
                }
            }
        }
        Some(OperationKind::Notify) => code! { handler.$method(operation) },
    }
}

/// Resolves the request with the expression `value`, which gives the output of
/// `variant`.
fn resolve(value: &Code, variant: &Variant, config: &CodeGeneratorConfig) -> Code {
    let serialize = variant
        .output
        .as_ref()
        .map(|output| serialize_value(value, output, config));

    code! {
        resolve(id, serializeEffectOutput { serializer in
            $serialize
        })
    }
}

fn output_type(variant: &Variant, config: &CodeGeneratorConfig) -> Code {
    variant.output.as_ref().map_or_else(
        || code! { Unit },
        |format| code::render_type(format, config),
    )
}
