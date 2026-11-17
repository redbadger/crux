//! Kotlin: `EffectSink`, the `EffectHandler` interface and
//! `EffectDispatcher`.

use std::io;

use facet_generate::generation::{
    CodeGeneratorConfig,
    bincode::kotlin::write_serialize_value,
    indent::{self, IndentWrite},
    kotlin::{Kotlin, escape_identifier, render_type, variant_class_name, write_doc},
};

use super::{
    super::{Member, Variant, lower_camel, qualify_for_namespace},
    Matched,
};

pub(super) fn emit(
    w: &mut dyn IndentWrite,
    m: &Matched<'_>,
    config: &CodeGeneratorConfig,
) -> io::Result<()> {
    emit_sink(w)?;
    emit_serialize_helper(w)?;
    emit_handler(w, m, config)?;
    emit_dispatcher(w, m, config)
}

fn emit_sink(w: &mut dyn IndentWrite) -> io::Result<()> {
    writeln!(w)?;
    write_doc(
        w,
        &[
            "Receives the items of a streaming effect.",
            "",
            "Every item sent is one resolution of the request that started the stream.",
        ],
    )?;
    write!(w, "fun interface EffectSink<in T> ")?;
    indent::block(w, |w| writeln!(w, "fun send(item: T)"))
}

fn emit_serialize_helper(w: &mut dyn IndentWrite) -> io::Result<()> {
    writeln!(w)?;
    write!(
        w,
        "private fun effectOutputBytes(body: (Serializer) -> Unit): ByteArray "
    )?;
    indent::block(w, |w| {
        writeln!(w, "val serializer = BincodeSerializer()")?;
        writeln!(w, "body(serializer)")?;
        writeln!(w, "return serializer.get_bytes()")
    })
}

fn emit_handler(
    w: &mut dyn IndentWrite,
    m: &Matched<'_>,
    config: &CodeGeneratorConfig,
) -> io::Result<()> {
    let members = m.members();
    if !members.is_empty() {
        return emit_grouped_handler(w, m, &members, config);
    }

    writeln!(w)?;
    write_doc(
        w,
        &[
            &format!("Handles every effect `{}` can carry.", m.name),
            "",
            "`EffectDispatcher` resolves each request for you, so there is no",
            "`resolve` to call at the wrong time or with the wrong bytes.",
        ],
    )?;
    write!(w, "interface EffectHandler ")?;
    indent::block(w, |w| {
        for variant in &m.variants {
            emit_method(w, variant, config)?;
        }
        Ok(())
    })
}

/// One method of a handler interface. A method other than `render` carries
/// the doc comment of its operation, and `render` does nothing by default.
fn emit_method(
    w: &mut dyn IndentWrite,
    variant: &Variant<'_>,
    config: &CodeGeneratorConfig,
) -> io::Result<()> {
    let method = lower_camel(variant.name);
    let operation = render_type(variant.operation, config);
    // `Core` handles the render operation, and its method has a doc of its
    // own, so only the other operations carry the operation's doc.
    if !variant.render {
        write_doc(w, variant.doc)?;
    }
    if variant.is_legacy() {
        writeln!(
            w,
            "fun {method}(operation: {operation}, requestId: UInt, resolve: (ByteArray) -> Unit)"
        )?;
    } else if variant.is_stream() {
        let output = render_output(variant, config);
        writeln!(
            w,
            "fun {method}(operation: {operation}, sink: EffectSink<{output}>)"
        )?;
    } else if variant.is_request() {
        let output = render_output(variant, config);
        writeln!(w, "suspend fun {method}(operation: {operation}): {output}")?;
    } else if variant.render {
        write_doc(
            w,
            &[
                &format!(
                    "`Core` handles `{}` itself, so this does nothing; implement it",
                    variant.name
                ),
                "only if you drive `EffectDispatcher` yourself.",
            ],
        )?;
        writeln!(w, "fun {method}(operation: {operation}) {{}}")?;
    } else {
        writeln!(w, "fun {method}(operation: {operation})")?;
    }

    Ok(())
}

/// The handler API when the app puts its effects into groups: one interface
/// for each group, and `EffectHandler` that extends them all and declares the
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
fn emit_grouped_handler(
    w: &mut dyn IndentWrite,
    m: &Matched<'_>,
    members: &[Member<'_>],
    config: &CodeGeneratorConfig,
) -> io::Result<()> {
    for member in members {
        writeln!(w)?;
        write_doc(
            w,
            &[format!(
                "Handles the effects of `{}` in the `{}` group.",
                m.name, member.name
            )],
        )?;
        write!(w, "interface {} ", member.handler())?;
        indent::block(w, |w| {
            for variant in &member.variants {
                emit_method(w, variant, config)?;
            }
            Ok(())
        })?;
    }

    let mut doc: Vec<String> = [
        &format!("Handles every effect `{}` can carry.", m.name),
        "",
        "`EffectDispatcher` resolves each request for you, so there is no",
        "`resolve` to call at the wrong time or with the wrong bytes.",
        "",
        "The methods of each group are in the group interfaces that this",
        "interface extends. To make a handler from one handler for each group,",
        "delegate each group interface to its handler. Then implement the",
        "methods of the effects in no group:",
        "",
        "```kotlin",
        "class AppEffectHandler(",
    ]
    .map(ToString::to_string)
    .to_vec();
    for member in members {
        doc.push(format!(
            "    {}: {},",
            escape_identifier(&member.parameter()),
            member.handler()
        ));
    }
    let delegates: Vec<String> = members
        .iter()
        .map(|member| {
            format!(
                "{} by {}",
                member.handler(),
                escape_identifier(&member.parameter())
            )
        })
        .collect();
    let has_ungrouped = m.ungrouped().any(|variant| !variant.render);
    if has_ungrouped {
        doc.push(format!(") : EffectHandler, {} {{", delegates.join(", ")));
        doc.push("    // The methods of the effects in no group.".to_string());
        doc.push("}".to_string());
    } else {
        doc.push(format!(") : EffectHandler, {}", delegates.join(", ")));
    }
    doc.push("```".to_string());

    writeln!(w)?;
    write_doc(w, &doc)?;
    let handlers: Vec<String> = members.iter().map(Member::handler).collect();
    write!(w, "interface EffectHandler : {} ", handlers.join(", "))?;
    indent::block(w, |w| {
        for variant in m.ungrouped() {
            emit_method(w, variant, config)?;
        }
        Ok(())
    })
}

fn emit_dispatcher(
    w: &mut dyn IndentWrite,
    m: &Matched<'_>,
    config: &CodeGeneratorConfig,
) -> io::Result<()> {
    let effect = m.name;

    writeln!(w)?;
    write_doc(
        w,
        &[
            "Routes each request to an `EffectHandler` and resolves it for you:",
            "never for a notification, once for a request, once per item for a",
            "stream.",
        ],
    )?;
    writeln!(w, "class EffectDispatcher(")?;
    indent::indent(w, |w| {
        writeln!(w, "private val handler: EffectHandler,")?;
        writeln!(w, "private val resolve: (UInt, ByteArray) -> Unit,")
    })?;
    write!(w, ") ")?;
    indent::block(w, |w| {
        write_doc(
            w,
            &["Route `effect`, the effect of the request `id`, to the `EffectHandler`."],
        )?;
        write!(w, "suspend fun dispatch(effect: {effect}, id: UInt) ")?;
        indent::block(w, |w| {
            write!(w, "when (effect) ")?;
            indent::block(w, |w| {
                for variant in &m.variants {
                    let class = variant_class_name(variant.name);
                    write!(w, "is {effect}.{class} -> ")?;
                    emit_arm(w, variant, &lower_camel(variant.name), config)?;
                }
                Ok(())
            })
        })
    })
}

/// The `dispatch(request)` entry point, as an extension function of
/// `EffectDispatcher` in the package of `Request`.
pub(super) fn emit_dispatch_request(
    w: &mut dyn IndentWrite,
    m: &Matched<'_>,
    config: &CodeGeneratorConfig,
) -> io::Result<()> {
    let dispatcher =
        qualify_for_namespace::<Kotlin>("EffectDispatcher", m.namespace, config, render_type);

    writeln!(w)?;
    write_doc(
        w,
        &["Route `request` to the `EffectHandler`, and resolve it with its `id`."],
    )?;
    writeln!(
        w,
        "suspend fun {dispatcher}.dispatch(request: Request) = dispatch(request.effect, request.id)"
    )?;

    Ok(())
}

fn emit_arm(
    w: &mut dyn IndentWrite,
    variant: &Variant<'_>,
    method: &str,
    config: &CodeGeneratorConfig,
) -> io::Result<()> {
    if variant.is_legacy() {
        writeln!(
            w,
            "handler.{method}(effect.value, id) {{ bytes -> resolve(id, bytes) }}"
        )?;
    } else if variant.is_stream() {
        write!(w, "handler.{method}(effect.value) ")?;
        indent::lambda(w, "item ->", |w| emit_resolve(w, "item", variant, config))?;
        writeln!(w)?;
    } else if variant.is_request() {
        indent::block(w, |w| {
            writeln!(w, "val output = handler.{method}(effect.value)")?;
            emit_resolve(w, "output", variant, config)
        })?;
    } else {
        writeln!(w, "handler.{method}(effect.value)")?;
    }

    Ok(())
}

fn emit_resolve(
    w: &mut dyn IndentWrite,
    value: &str,
    variant: &Variant<'_>,
    config: &CodeGeneratorConfig,
) -> io::Result<()> {
    write!(w, "resolve(id, effectOutputBytes ")?;
    indent::lambda(w, "serializer ->", |w| {
        if let Some(output) = &variant.output {
            write_serialize_value(w, value, output, config)?;
        }
        Ok(())
    })?;
    writeln!(w, ")")
}

fn render_output(variant: &Variant<'_>, config: &CodeGeneratorConfig) -> String {
    variant
        .output
        .as_ref()
        .map_or_else(|| "Unit".to_string(), |format| render_type(format, config))
}
