//! TypeScript: `EffectSink`, the `EffectHandler` interface and
//! `EffectDispatcher`.

use facet_generate::{
    Registry,
    generation::{
        CodeGeneratorConfig, GenerationError,
        bincode::typescript::serialize_value,
        code::{Code, code},
        plugin::Item,
        typescript::code,
    },
};

use super::{
    super::{Member, Variant, lower_camel},
    AppEffect,
};
use crate::OperationKind;

/// Rejects a type called `Pick` if the effect has groups. `registry` has the
/// types of the module of the effect.
///
/// The signature of `groupedEffectHandler` uses the TypeScript utility type
/// `Pick` (see [`grouped_handler`]). A type of the module with this name would
/// hide it, and the generated code would not compile.
pub(super) fn check(m: &AppEffect, registry: &Registry) -> Result<(), GenerationError> {
    if m.members().is_empty() {
        return Ok(());
    }
    let clash = registry
        .keys()
        .find(|name| code::type_name(&name.name).as_str() == "Pick");
    clash.map_or(Ok(()), |name| {
        Err(GenerationError::Invalid(format!(
            "TypeScript: type `{}` is in the module of effect `{}`, which has groups. The generated `groupedEffectHandler` uses the utility type `Pick`, which the type would hide. Rename the type with `#[facet(rename = \"...\")]`.",
            name.name, m.name.name
        )))
    })
}

/// The handler API. `m` refers to each type as `config`'s module does.
pub(super) fn items(m: &AppEffect, config: &CodeGeneratorConfig) -> Vec<Item> {
    let members = m.members();
    let mut items = vec![Item::interface("EffectSink", EFFECT_SINK)];
    if members.is_empty() {
        items.push(Item::interface("EffectHandler", handler(m, config)));
    } else {
        items.extend(members.iter().map(|member| {
            Item::interface(member.handler(), group_handler(m, member, config))
                .origin(member.origin())
        }));
        items.push(Item::interface(
            "EffectHandler",
            extended_handler(m, &members, config),
        ));
        items.push(Item::function(
            "groupedEffectHandler",
            grouped_handler(m, &members, config),
        ));
    }
    items.push(Item::class("EffectDispatcher", dispatcher(m, config)));
    items
}

const EFFECT_SINK: Code = code! {
    /**
     * Receives the items of a streaming effect.
     *
     * Every item sent is one resolution of the request that started the stream.
     */
    export interface EffectSink<T> {
        send(item: T): void;
    }
};

fn handler(m: &AppEffect, config: &CodeGeneratorConfig) -> Code {
    let effect = code::type_name(&m.name.name);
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

/// The interface of the group `member`.
fn group_handler(m: &AppEffect, member: &Member<'_>, config: &CodeGeneratorConfig) -> Code {
    let effect = code::type_name(&m.name.name);
    let group = Code::raw(member.name);
    let handler = Code::raw(member.handler());
    let methods: Vec<Code> = member.variants.iter().map(|v| method(v, config)).collect();

    code! {
        /** Handles the effects of `«effect»` in the `«group»` group. */
        export interface $handler {
            $methods
        }
    }
}

/// `EffectHandler` when the app puts its effects into groups. It extends the
/// interface of each group, and declares the methods of the variants in no
/// group.
fn extended_handler(m: &AppEffect, members: &[Member<'_>], config: &CodeGeneratorConfig) -> Code {
    let effect = code::type_name(&m.name.name);
    let handlers: Vec<Code> = members.iter().map(|m| Code::raw(m.handler())).collect();
    let methods: Vec<Code> = m.ungrouped().map(|v| method(v, config)).collect();

    code! {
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
fn grouped_handler(m: &AppEffect, members: &[Member<'_>], config: &CodeGeneratorConfig) -> Code {
    let ungrouped: Vec<&Variant> = m.ungrouped().filter(|variant| !variant.render).collect();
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
        .map(|variant| code::string_literal(&lower_camel(&variant.name)))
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
        let target = if ungrouped.is_empty() {
            code! { ungrouped? }
        } else {
            code! { ungrouped }
        };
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
    let target = code! { ungrouped };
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
fn grouped_handler_doc(render: Option<&Variant>, has_ungrouped: bool) -> Code {
    let ungrouped = has_ungrouped.then(|| {
        code!(
            r"
            `ungrouped` has the methods of the effects in no group, and each of
            these methods forwards to it.
            "
        )
    });
    let render = render.map(|variant| {
        let render = Code::raw(lower_camel(&variant.name));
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
fn forwarder(target: &Code, variant: &Variant, config: &CodeGeneratorConfig) -> Code {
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
fn method(variant: &Variant, config: &CodeGeneratorConfig) -> Code {
    if variant.render && variant.kind == Some(OperationKind::Notify) {
        // `Core` handles the render operation, so its method has a doc of its own.
        let name = Code::raw(&variant.name);
        let method = method_name(variant);
        let operation = code::render_type(&variant.operation, config);
        return code! {
            /**
             * `Core` handles `«name»` itself, so this is optional; implement it
             * only if you drive `EffectDispatcher` yourself.
             */
            $method?(operation: $operation): void;
        };
    }

    let doc = code::doc(&variant.doc);
    let signature = signature(variant, config);
    code! {
        $doc
        $signature;
    }
}

/// The signature of the handler method for `variant`, without the `;` of an
/// interface member.
fn signature(variant: &Variant, config: &CodeGeneratorConfig) -> Code {
    let method = method_name(variant);
    let operation = code::render_type(&variant.operation, config);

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

fn dispatcher(m: &AppEffect, config: &CodeGeneratorConfig) -> Code {
    let effect = code::type_name(&m.name.name);
    // The module of the effect cannot import `Request` from ROOT, so the
    // overload takes any value with the same shape as a `Request`.
    let request = code! {
        { readonly id: uint32; readonly effect: $effect }
    };
    let cases: Vec<Code> = m.variants.iter().map(|v| case(v, config)).collect();

    code! {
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
    }
}

/// The `case` of the dispatcher for `variant`.
fn case(variant: &Variant, config: &CodeGeneratorConfig) -> Code {
    let kind = code::string_literal(&variant.name);
    let call = call(variant, config);

    code! {
        case $kind: {
            $call
            break;
        }
    }
}

/// The call of the handler method for `variant`.
fn call(variant: &Variant, config: &CodeGeneratorConfig) -> Code {
    let method = method_name(variant);

    match variant.kind {
        None => code! {
            this.handler.$method(effect.value, id, (bytes) => this.resolve(id, bytes));
        },
        Some(OperationKind::Stream) => {
            let resolve = resolve(&code! { item }, variant, config);
            code! {
                this.handler.$method(effect.value, {
                    send: (item) => {
                        $resolve
                    },
                });
            }
        }
        Some(OperationKind::Request) => {
            let resolve = resolve(&code! { output }, variant, config);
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
    }
}

/// Resolves the request with the variable `value`, which holds the output of
/// `variant`.
fn resolve(value: &Code, variant: &Variant, config: &CodeGeneratorConfig) -> Code {
    let serialize = variant
        .output
        .as_ref()
        .map(|output| serialize_value(value, output, config));

    code! {
        const serializer = new BincodeSerializer();
        $serialize
        this.resolve(id, serializer.getBytes());
    }
}

fn method_name(variant: &Variant) -> Code {
    code::property_key(&lower_camel(&variant.name))
}

fn output_type(variant: &Variant, config: &CodeGeneratorConfig) -> Code {
    variant.output.as_ref().map_or_else(
        || code! { void },
        |format| code::render_type(format, config),
    )
}
