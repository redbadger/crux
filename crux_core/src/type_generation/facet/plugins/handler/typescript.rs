//! TypeScript: `EffectSink`, the `EffectHandler` interface and
//! `EffectDispatcher`.

use std::io;

use facet_generate::generation::{
    CodeGeneratorConfig,
    bincode::typescript::write_serialize_value,
    code::{Code, code},
    indent::IndentWrite,
    typescript::code,
};

use super::{
    super::{Member, Variant, lower_camel},
    Matched,
};
use crate::OperationKind;

pub(super) fn emit(
    w: &mut dyn IndentWrite,
    m: &Matched<'_>,
    config: &CodeGeneratorConfig,
) -> io::Result<()> {
    let sink = sink();
    let members = m.members();
    let handler = if members.is_empty() {
        handler(m, config)
    } else {
        extended_handler(m, &members, config)
    };
    let grouped = (!members.is_empty()).then(|| grouped_handler(m, &members, config));
    let dispatcher = dispatcher(m, config)?;

    code! {

        $sink

        $handler

        $grouped

        $dispatcher
    }
    .write(w)
}

fn sink() -> Code {
    code! {
        /**
         * Receives the items of a streaming effect.
         *
         * Every item sent is one resolution of the request that started the stream.
         */
        export interface EffectSink<T> {
            send(item: T): void;
        }
    }
}

fn handler(m: &Matched<'_>, config: &CodeGeneratorConfig) -> Code {
    let effect = code::type_name(m.name);
    let methods: Vec<Code> = m.variants.iter().map(|v| method(v, config)).collect();

    code! {
        /**
         * Handles every effect `«effect»` can carry.
         *
         * `EffectDispatcher` resolves each request for you, so there is no
         * `resolve` to call at the wrong time or with the wrong bytes.
         */
        export interface EffectHandler {
            $methods
        }
    }
}

/// The handler API when the app puts its effects into groups: one interface
/// for each group, and `EffectHandler`, which extends them all and declares the
/// methods of the variants in no group.
fn extended_handler(m: &Matched<'_>, members: &[Member<'_>], config: &CodeGeneratorConfig) -> Code {
    let effect = code::type_name(m.name);
    let groups: Vec<Code> = members
        .iter()
        .map(|member| {
            let group = Code::raw(member.name);
            let handler = Code::raw(member.handler());
            let methods: Vec<Code> = member.variants.iter().map(|v| method(v, config)).collect();
            code! {
                /** Handles the effects of `«effect»` in the `«group»` group. */
                export interface $handler {
                    $methods
                }
            }
        })
        .collect();
    let handlers: Vec<Code> = members.iter().map(|m| Code::raw(m.handler())).collect();
    let methods: Vec<Code> = m.ungrouped().map(|v| method(v, config)).collect();

    code! {
        $(groups "\n\n")

        /**
         * Handles every effect `«effect»` can carry.
         *
         * `EffectDispatcher` resolves each request for you, so there is no
         * `resolve` to call at the wrong time or with the wrong bytes.
         *
         * The methods of each group are in the group interfaces that this
         * interface extends. To make a handler from one handler for each
         * group, use `groupedEffectHandler`.
         */
        export interface EffectHandler extends $(handlers ", ") {
            $methods
        }
    }
}

/// `groupedEffectHandler`, which makes an `EffectHandler` from one handler
/// for each group and the methods of the variants in no group.
///
/// The type of the second argument is a `Pick` of `EffectHandler`, so a
/// missing method is reported by name, and each method keeps its doc.
///
/// A group name is in upper camel case, so its key in `groups` is a valid
/// property name, even if it is a keyword (`default`).
///
/// The render variant is in no group, and its method is optional. Thus the
/// second argument can have it, and the returned object always has a method
/// that forwards to it if it is there. If it is not there, that method does
/// nothing, as `EffectDispatcher` does for a handler without `render`. If
/// every other variant is in a group, the second argument is optional.
///
/// The function forwards each method explicitly. An object spread of the
/// handlers would not copy the methods of a class instance, because they are
/// on its prototype.
fn grouped_handler(m: &Matched<'_>, members: &[Member<'_>], config: &CodeGeneratorConfig) -> Code {
    let ungrouped: Vec<&Variant<'_>> = m.ungrouped().filter(|variant| !variant.render).collect();
    let render = m.render_variant();

    let doc = grouped_handler_doc(render, !ungrouped.is_empty());
    let groups: Vec<Code> = members
        .iter()
        .map(|member| {
            let parameter = Code::raw(member.parameter());
            let handler = Code::raw(member.handler());
            code! { $parameter: $handler }
        })
        .collect();
    let names: Vec<Code> = render
        .into_iter()
        .chain(ungrouped.iter().copied())
        .map(|variant| code::string_literal(&lower_camel(variant.name)))
        .collect();
    let ungrouped_parameter = if !ungrouped.is_empty() {
        Some(code! { ungrouped: Pick<EffectHandler, $(names " | ")>, })
    } else if !names.is_empty() {
        Some(code! { ungrouped?: Pick<EffectHandler, $(names " | ")>, })
    } else {
        None
    };

    let render_forwarder = render.map(|variant| {
        // The method of `ungrouped` is called on `ungrouped`, so `this` is
        // `ungrouped` in it, as in the other forwarders.
        let signature = signature(variant, config);
        let method = method_name(variant);
        let target = Code::raw(if ungrouped.is_empty() {
            "ungrouped?"
        } else {
            "ungrouped"
        });
        code! {
            $signature {
                $target.$method?.(operation);
            },
        }
    });
    let group_forwarders = members.iter().flat_map(|member| {
        let parameter = Code::raw(member.parameter());
        let target = code! { groups.$parameter };
        member
            .variants
            .iter()
            .map(move |variant| forwarder(&target, variant, config))
    });
    let target = Code::raw("ungrouped");
    let ungrouped_forwarders = ungrouped
        .iter()
        .map(|variant| forwarder(&target, variant, config));
    let forwarders: Vec<Code> = render_forwarder
        .into_iter()
        .chain(group_forwarders)
        .chain(ungrouped_forwarders)
        .collect();

    code! {
        $doc
        export function groupedEffectHandler(
            groups: { $(groups "; ") },
            $ungrouped_parameter
        ): EffectHandler {
            return {
                $forwarders
            };
        }
    }
}

/// The doc comment of `groupedEffectHandler`. `has_ungrouped` is whether a
/// variant other than `render` is in no group.
///
/// The template is the text of the comment, and `code::doc` adds the `*` to
/// each line. In a comment, an empty paragraph would leave its `*`.
fn grouped_handler_doc(render: Option<&Variant<'_>>, has_ungrouped: bool) -> Code {
    let ungrouped = has_ungrouped.then(|| {
        code!(
            r"
            `ungrouped` has the methods of the effects in no group, and each of
            these methods forwards to it.
            "
        )
    });
    let render = render.map(|variant| {
        let render = Code::raw(lower_camel(variant.name));
        if has_ungrouped {
            code!(
                r"
                `«render»` is optional in `ungrouped`. If `ungrouped` has `«render»`,
                `«render»` forwards to it. If not, `«render»` does nothing.
                "
            )
        } else {
            code!(
                r"
                `ungrouped` is optional. If it has `«render»`, `«render»` forwards to it.
                If not, `«render»` does nothing.
                "
            )
        }
    });

    let text = code!(
        r"
        Makes an `EffectHandler` from one handler for each group. Each method of
        a group forwards to the handler of that group.

        «ungrouped»

        «render»
        "
    );
    code::doc(&text.as_str().lines().collect::<Vec<_>>())
}

/// One method of the object that `groupedEffectHandler` returns. It calls the
/// same method on `target`, so `this` is `target` in that method.
fn forwarder(target: &Code, variant: &Variant<'_>, config: &CodeGeneratorConfig) -> Code {
    let signature = signature(variant, config);
    let method = method_name(variant);
    let call = match variant.kind {
        None => code! { $target.$method(operation, requestId, resolve); },
        Some(OperationKind::Stream) => code! { $target.$method(operation, sink); },
        Some(OperationKind::Request) => code! { return $target.$method(operation); },
        Some(OperationKind::Notify) => code! { $target.$method(operation); },
    };

    code! {
        $signature {
            $call
        },
    }
}

/// The method of a handler interface for `variant`.
fn method(variant: &Variant<'_>, config: &CodeGeneratorConfig) -> Code {
    if variant.render && variant.kind == Some(OperationKind::Notify) {
        // `Core` handles the render operation, so its method has a doc of its own.
        let name = Code::raw(variant.name);
        let method = method_name(variant);
        let operation = code::render_type(variant.operation, config);
        return code! {
            /**
             * `Core` handles `«name»` itself, so this is optional; implement it
             * only if you drive `EffectDispatcher` yourself.
             */
            $method?(operation: $operation): void;
        };
    }

    let doc = code::doc(variant.doc);
    let signature = signature(variant, config);
    code! {
        $doc
        $signature;
    }
}

/// The signature of the handler method for `variant`, without the `;` of an
/// interface member.
fn signature(variant: &Variant<'_>, config: &CodeGeneratorConfig) -> Code {
    let method = method_name(variant);
    let operation = code::render_type(variant.operation, config);

    match variant.kind {
        None => code! {
            $method(operation: $operation, requestId: uint32, resolve: (bytes: Uint8Array) => void): void
        },
        Some(OperationKind::Stream) => {
            let output = output_type(variant, config);
            code! { $method(operation: $operation, sink: EffectSink<$output>): void }
        }
        Some(OperationKind::Request) => {
            let output = output_type(variant, config);
            code! { $method(operation: $operation): Promise<$output> }
        }
        Some(OperationKind::Notify) => code! { $method(operation: $operation): void },
    }
}

fn dispatcher(m: &Matched<'_>, config: &CodeGeneratorConfig) -> io::Result<Code> {
    let effect = code::type_name(m.name);
    // The module of the effect cannot import `Request` from ROOT, so the
    // overload takes any value with the same shape as a `Request`.
    let request = code! {
        { readonly id: uint32; readonly effect: $effect }
    };
    let cases = m
        .variants
        .iter()
        .map(|v| case(v, config))
        .collect::<io::Result<Vec<Code>>>()?;

    Ok(code! {
        /**
         * Routes each request to an `EffectHandler` and resolves it for you:
         * never for a notification, once for a request, once per item for a
         * stream.
         */
        export class EffectDispatcher {
            constructor(
                private readonly handler: EffectHandler,
                private readonly resolve: (id: uint32, bytes: Uint8Array) => void,
            ) {}

            /** Route `request` to the `EffectHandler`, and resolve it with its `id`. */
            public dispatch(request: $request): void;
            /** Route `effect`, the effect of the request `id`, to the `EffectHandler`. */
            public dispatch(effect: $effect, id: uint32): void;
            public dispatch(target: $effect | $request, requestId?: uint32): void {
                if (requestId === undefined) {
                    const request = target as $request;
                    this.dispatch(request.effect, request.id);
                    return;
                }
                const id = requestId;
                const effect = target as $effect;
                switch (effect.kind) {
                    $cases
                }
            }
        }
    })
}

/// The `case` of the dispatcher for `variant`.
fn case(variant: &Variant<'_>, config: &CodeGeneratorConfig) -> io::Result<Code> {
    let kind = code::string_literal(variant.name);
    let call = call(variant, config)?;

    Ok(code! {
        case $kind: {
            $call
            break;
        }
    })
}

/// The call of the handler method for `variant`.
fn call(variant: &Variant<'_>, config: &CodeGeneratorConfig) -> io::Result<Code> {
    let method = method_name(variant);

    Ok(match variant.kind {
        None => code! {
            this.handler.$method(effect.value, id, (bytes) => this.resolve(id, bytes));
        },
        Some(OperationKind::Stream) => {
            let resolve = resolve("item", variant, config)?;
            code! {
                this.handler.$method(effect.value, {
                    send: (item) => {
                        $resolve
                    },
                });
            }
        }
        Some(OperationKind::Request) => {
            let resolve = resolve("output", variant, config)?;
            code! {
                void this.handler.$method(effect.value).then((output) => {
                    $resolve
                });
            }
        }
        Some(OperationKind::Notify) if variant.render => {
            code! { this.handler.$method?.(effect.value); }
        }
        Some(OperationKind::Notify) => code! { this.handler.$method(effect.value); },
    })
}

/// Resolves the request with the variable `value`, which holds the output of
/// `variant`.
fn resolve(value: &str, variant: &Variant<'_>, config: &CodeGeneratorConfig) -> io::Result<Code> {
    let serialize = variant
        .output
        .as_ref()
        .map(|output| Code::from_writer(|w| write_serialize_value(w, value, output, config)))
        .transpose()?;

    Ok(code! {
        const serializer = new BincodeSerializer();
        $serialize
        this.resolve(id, serializer.getBytes());
    })
}

fn method_name(variant: &Variant<'_>) -> Code {
    code::property_key(&lower_camel(variant.name))
}

fn output_type(variant: &Variant<'_>, config: &CodeGeneratorConfig) -> Code {
    variant.output.as_ref().map_or_else(
        || Code::raw("void"),
        |format| code::render_type(format, config),
    )
}
