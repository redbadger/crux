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

use super::{super::Variant, super::lower_camel, Matched};
use crate::OperationKind;

pub(super) fn emit(
    w: &mut dyn IndentWrite,
    m: &Matched<'_>,
    config: &CodeGeneratorConfig,
) -> io::Result<()> {
    let sink = sink();
    let handler = handler(m, config);
    let dispatcher = dispatcher(m, config)?;

    code! {

        $sink

        $handler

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

/// The method of `EffectHandler` for `variant`.
fn method(variant: &Variant<'_>, config: &CodeGeneratorConfig) -> Code {
    let doc = code::doc(variant.doc);
    let method = method_name(variant);
    let operation = code::render_type(variant.operation, config);

    match variant.kind {
        None => code! {
            $doc
            $method(operation: $operation, requestId: uint32, resolve: (bytes: Uint8Array) => void): void;
        },
        Some(OperationKind::Stream) => {
            let output = output_type(variant, config);
            code! {
                $doc
                $method(operation: $operation, sink: EffectSink<$output>): void;
            }
        }
        Some(OperationKind::Request) => {
            let output = output_type(variant, config);
            code! {
                $doc
                $method(operation: $operation): Promise<$output>;
            }
        }
        Some(OperationKind::Notify) if variant.render => {
            // `Core` handles the render operation, so its method has a doc of its own.
            let name = Code::raw(variant.name);
            code! {
                /**
                 * `Core` handles `«name»` itself, so this is optional; implement it
                 * only if you drive `EffectDispatcher` yourself.
                 */
                $method?(operation: $operation): void;
            }
        }
        Some(OperationKind::Notify) => code! {
            $doc
            $method(operation: $operation): void;
        },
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
