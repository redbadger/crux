//! Kotlin: `EffectSink`, the `EffectHandler` interface and
//! `EffectDispatcher`.

use std::io;

use facet_generate::{
    generation::{
        CodeGeneratorConfig,
        bincode::kotlin::write_serialize_value,
        code::{Code, code},
        indent::IndentWrite,
        kotlin::{Kotlin, code, render_type},
    },
    reflection::format::Namespace,
};

use super::{
    super::{Member, Variant, lower_camel, qualify_for_namespace},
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
        extended_handler(m, &members, config)
    };
    let dispatcher = dispatcher(m, config)?;

    code! {

        $sink

        $serialize_helper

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
        fun interface EffectSink<in T> {
            fun send(item: T)
        }
    }
}

fn serialize_helper() -> Code {
    code! {
        private fun effectOutputBytes(body: (Serializer) -> Unit): ByteArray {
            val serializer = BincodeSerializer()
            body(serializer)
            return serializer.get_bytes()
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
        interface EffectHandler {
            $methods
        }
    }
}

/// The handler API when the app puts its effects into groups: one interface
/// for each group, and `EffectHandler`, which extends them all and declares the
/// methods of the variants in no group.
///
/// Kotlin needs no generated type to forward the methods of a group. The app
/// writes its own handler class and delegates each group interface to a
/// handler with `NetworkHandler by network`. The doc comment of
/// `EffectHandler` shows this.
///
/// Delegation works because `EffectHandler` does not declare the methods of
/// the groups again. If it did, each method would come from two
/// supertypes, and Kotlin would ask for an explicit override.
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
                interface $handler {
                    $methods
                }
            }
        })
        .collect();
    let doc = extended_handler_doc(m, members);
    let handlers: Vec<Code> = members.iter().map(|m| Code::raw(m.handler())).collect();
    let methods: Vec<Code> = m.ungrouped().map(|v| method(v, config)).collect();

    code! {
        $(groups "\n\n")

        $doc
        interface EffectHandler : $(handlers ", ") {
            $methods
        }
    }
}

/// The doc comment of an `EffectHandler` that extends the group interfaces. It
/// has an example of a handler class with one parameter for each group.
///
/// The template is the text of the comment, and `code::doc` adds the `*` to
/// each line. In a comment, a hole with more than one line would not add it.
fn extended_handler_doc(m: &Matched<'_>, members: &[Member<'_>]) -> Code {
    let effect = code::type_name(m.name);
    let (parameters, delegates): (Vec<Code>, Vec<Code>) = members
        .iter()
        .map(|member| {
            let parameter = code::escape_identifier(&member.parameter());
            let handler = Code::raw(member.handler());
            (
                code! { $parameter: $handler },
                code! { $handler by $parameter },
            )
        })
        .unzip();
    let body = m
        .ungrouped()
        .any(|variant| !variant.render)
        .then(|| Code::raw(" {\n    // The methods of the effects in no group.\n}"));

    let text = code!(
        r#"
        Handles every effect `«effect»` can carry.

        `EffectDispatcher` resolves each request for you, so there is no
        `resolve` to call at the wrong time or with the wrong bytes.

        The methods of each group are in the group interfaces that this
        interface extends. To make a handler from one handler for each group,
        delegate each group interface to its handler. Then implement the
        methods of the effects in no group:

        ```kotlin
        class AppEffectHandler(
            «parameters ",\n"»,
        ) : EffectHandler, «delegates ", "»«body»
        ```
        "#
    );
    code::doc(&text.as_str().lines().collect::<Vec<_>>())
}

/// The method of a handler interface for `variant`.
fn method(variant: &Variant<'_>, config: &CodeGeneratorConfig) -> Code {
    let doc = code::doc(variant.doc);
    let method = method_name(variant);
    let operation = code::render_type(variant.operation, config);

    match variant.kind {
        None => code! {
            $doc
            fun $method(operation: $operation, requestId: UInt, resolve: (ByteArray) -> Unit)
        },
        Some(OperationKind::Stream) => {
            let output = output_type(variant, config);
            code! {
                $doc
                fun $method(operation: $operation, sink: EffectSink<$output>)
            }
        }
        Some(OperationKind::Request) => {
            let output = output_type(variant, config);
            code! {
                $doc
                suspend fun $method(operation: $operation): $output
            }
        }
        Some(OperationKind::Notify) if variant.render => {
            // `Core` handles the render operation, so its method has a doc of its own.
            let name = Code::raw(variant.name);
            code! {
                /**
                 * `Core` handles `«name»` itself, so this does nothing; implement it
                 * only if you drive `EffectDispatcher` yourself.
                 */
                fun $method(operation: $operation) {}
            }
        }
        Some(OperationKind::Notify) => code! {
            $doc
            fun $method(operation: $operation)
        },
    }
}

fn dispatcher(m: &Matched<'_>, config: &CodeGeneratorConfig) -> io::Result<Code> {
    let effect = code::type_name(m.name);
    let arms = m
        .variants
        .iter()
        .map(|variant| {
            let class = code::nested_variant_class_name(m.name, variant.name);
            let call = call(variant, config)?;
            Ok(code! { is $effect.$class -> $call })
        })
        .collect::<io::Result<Vec<Code>>>()?;

    Ok(code! {
        /**
         * Routes each request to an `EffectHandler` and resolves it for you:
         * never for a notification, once for a request, once per item for a
         * stream.
         */
        class EffectDispatcher(
            private val handler: EffectHandler,
            private val resolve: (UInt, ByteArray) -> Unit,
        ) {
            /** Route `effect`, the effect of the request `id`, to the `EffectHandler`. */
            suspend fun dispatch(effect: $effect, id: UInt) {
                when (effect) {
                    $arms
                }
            }
        }
    })
}

/// The `dispatch(request)` entry point, as an extension function of
/// `EffectDispatcher` in the package of `Request`.
pub(super) fn emit_dispatch_request(
    w: &mut dyn IndentWrite,
    namespace: &Namespace,
    config: &CodeGeneratorConfig,
) -> io::Result<()> {
    let dispatcher = Code::raw(qualify_for_namespace::<Kotlin>(
        "EffectDispatcher",
        namespace,
        config,
        render_type,
    ));

    code! {

        /** Route `request` to the `EffectHandler`, and resolve it with its `id`. */
        suspend fun $dispatcher.dispatch(request: Request) = dispatch(request.effect, request.id)
    }
    .write(w)
}

/// The call of the handler method for `variant`.
fn call(variant: &Variant<'_>, config: &CodeGeneratorConfig) -> io::Result<Code> {
    let method = method_name(variant);

    Ok(match variant.kind {
        None => code! { handler.$method(effect.value, id) { bytes -> resolve(id, bytes) } },
        Some(OperationKind::Stream) => {
            let resolve = resolve("item", variant, config)?;
            code! {
                handler.$method(effect.value) { item ->
                    $resolve
                }
            }
        }
        Some(OperationKind::Request) => {
            let resolve = resolve("output", variant, config)?;
            code! {
                {
                    val output = handler.$method(effect.value)
                    $resolve
                }
            }
        }
        Some(OperationKind::Notify) => code! { handler.$method(effect.value) },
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
        resolve(id, effectOutputBytes { serializer ->
            $serialize
        })
    })
}

/// The name of the handler method for `variant`, escaped if it is a Kotlin
/// keyword.
fn method_name(variant: &Variant<'_>) -> Code {
    code::escape_identifier(&lower_camel(variant.name))
}

fn output_type(variant: &Variant<'_>, config: &CodeGeneratorConfig) -> Code {
    variant.output.as_ref().map_or_else(
        || Code::raw("Unit"),
        |format| code::render_type(format, config),
    )
}
