//! TypeScript: `EffectSink`, the `EffectHandler` interface and
//! `EffectDispatcher`.

use std::io;

use facet_generate::generation::{
    CodeGeneratorConfig,
    bincode::typescript::write_serialize_value,
    indent::{self, IndentWrite},
    typescript::{render_type, write_doc},
};

use super::{
    super::{Member, Variant, lower_camel},
    Matched,
};

pub(super) fn emit(
    w: &mut dyn IndentWrite,
    m: &Matched<'_>,
    config: &CodeGeneratorConfig,
) -> io::Result<()> {
    emit_sink(w)?;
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
    write!(w, "export interface EffectSink<T> ")?;
    indent::block(w, |w| writeln!(w, "send(item: T): void;"))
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
    write!(w, "export interface EffectHandler ")?;
    indent::block(w, |w| {
        for variant in &m.variants {
            emit_method(w, variant, config)?;
        }
        Ok(())
    })
}

/// One method of a handler interface. A method other than `render` carries
/// the doc comment of its operation, and `render` is optional.
fn emit_method(
    w: &mut dyn IndentWrite,
    variant: &Variant<'_>,
    config: &CodeGeneratorConfig,
) -> io::Result<()> {
    // `Core` handles the render operation, and its method has a doc of its
    // own, so only the other operations carry the operation's doc.
    if !variant.render {
        write_doc(w, variant.doc)?;
    }
    if variant.render && !variant.is_legacy() && !variant.is_stream() && !variant.is_request() {
        write_doc(
            w,
            &[
                &format!(
                    "`Core` handles `{}` itself, so this is optional; implement it",
                    variant.name
                ),
                "only if you drive `EffectDispatcher` yourself.",
            ],
        )?;
        let method = lower_camel(variant.name);
        let operation = render_type(variant.operation, config);
        writeln!(w, "{method}?(operation: {operation}): void;")?;
    } else {
        writeln!(w, "{};", signature(variant, config))?;
    }

    Ok(())
}

/// The signature of the handler method for `variant`, without the `;` of
/// an interface member.
fn signature(variant: &Variant<'_>, config: &CodeGeneratorConfig) -> String {
    let method = lower_camel(variant.name);
    let operation = render_type(variant.operation, config);
    if variant.is_legacy() {
        format!(
            "{method}(operation: {operation}, requestId: uint32, resolve: (bytes: Uint8Array) => void): void"
        )
    } else if variant.is_stream() {
        let output = render_output(variant, config);
        format!("{method}(operation: {operation}, sink: EffectSink<{output}>): void")
    } else if variant.is_request() {
        let output = render_output(variant, config);
        format!("{method}(operation: {operation}): Promise<{output}>")
    } else {
        format!("{method}(operation: {operation}): void")
    }
}

/// The handler API when the app puts its effects into groups: one interface
/// for each group, `EffectHandler` that extends them all and declares the
/// methods of the variants in no group, and the function
/// `groupedEffectHandler`.
///
/// `groupedEffectHandler` takes an object with one handler for each group and
/// an object with the methods of the variants in no group, `render` included.
/// It returns an `EffectHandler` that forwards each method to one of these.
/// The type of the second argument is a `Pick` of `EffectHandler`, so a
/// missing method is reported by name, and each method keeps its doc.
///
/// The function forwards each method explicitly. An object spread of the
/// handlers would not copy the methods of a class instance, because they are
/// on its prototype.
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
        write!(w, "export interface {} ", member.handler())?;
        indent::block(w, |w| {
            for variant in &member.variants {
                emit_method(w, variant, config)?;
            }
            Ok(())
        })?;
    }

    writeln!(w)?;
    write_doc(
        w,
        &[
            &format!("Handles every effect `{}` can carry.", m.name),
            "",
            "`EffectDispatcher` resolves each request for you, so there is no",
            "`resolve` to call at the wrong time or with the wrong bytes.",
            "",
            "The methods of each group are in the group interfaces that this",
            "interface extends. To make a handler from one handler for each",
            "group, use `groupedEffectHandler`.",
        ],
    )?;
    let handlers: Vec<String> = members.iter().map(Member::handler).collect();
    write!(
        w,
        "export interface EffectHandler extends {} ",
        handlers.join(", ")
    )?;
    indent::block(w, |w| {
        for variant in m.ungrouped() {
            emit_method(w, variant, config)?;
        }
        Ok(())
    })?;

    emit_grouped_function(w, m, members, config)
}

/// `groupedEffectHandler`, which makes an `EffectHandler` from one handler
/// for each group and the methods of the variants in no group.
///
/// A group name is in upper camel case, so its key in `groups` is a valid
/// property name, even if it is a keyword (`default`).
///
/// The render variant is in no group, and its method is optional. Thus the
/// second argument can have it, and the returned object always has a method
/// that forwards to it if it is there. If it is not there, that method does
/// nothing, as `EffectDispatcher` does for a handler without `render`. If
/// every other variant is in a group, the second argument is optional.
fn emit_grouped_function(
    w: &mut dyn IndentWrite,
    m: &Matched<'_>,
    members: &[Member<'_>],
    config: &CodeGeneratorConfig,
) -> io::Result<()> {
    let ungrouped: Vec<&Variant<'_>> = m.ungrouped().filter(|variant| !variant.render).collect();
    let render = m.render_variant();

    writeln!(w)?;
    let mut doc = vec![
        "Makes an `EffectHandler` from one handler for each group. Each method of".to_string(),
        "a group forwards to the handler of that group.".to_string(),
    ];
    if !ungrouped.is_empty() {
        doc.extend([
            String::new(),
            "`ungrouped` has the methods of the effects in no group, and each of".to_string(),
            "these methods forwards to it.".to_string(),
        ]);
    }
    if let Some(render) = render {
        let method = lower_camel(render.name);
        doc.push(String::new());
        if ungrouped.is_empty() {
            doc.extend([
                format!(
                    "`ungrouped` is optional. If it has `{method}`, `{method}` forwards to it."
                ),
                format!("If not, `{method}` does nothing."),
            ]);
        } else {
            doc.extend([
                format!("`{method}` is optional in `ungrouped`. If `ungrouped` has `{method}`,"),
                format!("`{method}` forwards to it. If not, `{method}` does nothing."),
            ]);
        }
    }
    write_doc(w, &doc)?;
    writeln!(w, "export function groupedEffectHandler(")?;
    let groups: Vec<String> = members
        .iter()
        .map(|member| format!("{}: {}", member.parameter(), member.handler()))
        .collect();
    let names: Vec<String> = render
        .into_iter()
        .chain(ungrouped.iter().copied())
        .map(|variant| format!(r#""{}""#, lower_camel(variant.name)))
        .collect();
    indent::indent(w, |w| {
        writeln!(w, "groups: {{ {} }},", groups.join("; "))?;
        if !ungrouped.is_empty() {
            writeln!(w, "ungrouped: Pick<EffectHandler, {}>,", names.join(" | "))?;
        } else if !names.is_empty() {
            writeln!(w, "ungrouped?: Pick<EffectHandler, {}>,", names.join(" | "))?;
        }
        Ok(())
    })?;
    write!(w, "): EffectHandler ")?;
    indent::block(w, |w| {
        write!(w, "return ")?;
        indent::expr_block(w, |w| {
            if let Some(render) = render {
                // The method of `ungrouped` is called on `ungrouped`, so `this` is
                // `ungrouped` in it, as in the other forwarders.
                let method = lower_camel(render.name);
                let target = if ungrouped.is_empty() {
                    "ungrouped?."
                } else {
                    "ungrouped."
                };
                write!(w, "{} ", signature(render, config))?;
                indent::expr_block(w, |w| writeln!(w, "{target}{method}?.(operation);"))?;
                writeln!(w, ",")?;
            }
            for member in members {
                let target = format!("groups.{}", member.parameter());
                for variant in &member.variants {
                    emit_forwarder(w, &target, variant, config)?;
                }
            }
            for variant in ungrouped {
                emit_forwarder(w, "ungrouped", variant, config)?;
            }
            Ok(())
        })?;
        writeln!(w, ";")
    })
}

/// One method of the object that `groupedEffectHandler` returns. It calls the
/// same method on `target`, so `this` is `target` in that method.
fn emit_forwarder(
    w: &mut dyn IndentWrite,
    target: &str,
    variant: &Variant<'_>,
    config: &CodeGeneratorConfig,
) -> io::Result<()> {
    write!(w, "{} ", signature(variant, config))?;
    indent::expr_block(w, |w| writeln!(w, "{}", forward(target, variant)))?;
    writeln!(w, ",")
}

/// The statement that forwards `variant` to the same method on `target`.
fn forward(target: &str, variant: &Variant<'_>) -> String {
    let method = lower_camel(variant.name);
    if variant.is_legacy() {
        format!("{target}.{method}(operation, requestId, resolve);")
    } else if variant.is_stream() {
        format!("{target}.{method}(operation, sink);")
    } else if variant.is_request() {
        format!("return {target}.{method}(operation);")
    } else {
        format!("{target}.{method}(operation);")
    }
}

fn emit_dispatcher(
    w: &mut dyn IndentWrite,
    m: &Matched<'_>,
    config: &CodeGeneratorConfig,
) -> io::Result<()> {
    writeln!(w)?;
    write_doc(
        w,
        &[
            "Routes each request to an `EffectHandler` and resolves it for you:",
            "never for a notification, once for a request, once per item for a",
            "stream.",
        ],
    )?;
    write!(w, "export class EffectDispatcher ")?;
    indent::block(w, |w| {
        writeln!(w, "constructor(")?;
        indent::indent(w, |w| {
            writeln!(w, "private readonly handler: EffectHandler,")?;
            writeln!(
                w,
                "private readonly resolve: (id: uint32, bytes: Uint8Array) => void,"
            )
        })?;
        writeln!(w, ") {{}}")?;
        writeln!(w)?;
        // The module of the effect cannot import `Request` from ROOT, so the
        // overload takes any value with the same shape as a `Request`.
        let effect = m.name;
        let request = format!("{{ readonly id: uint32; readonly effect: {effect} }}");
        write_doc(
            w,
            &["Route `request` to the `EffectHandler`, and resolve it with its `id`."],
        )?;
        writeln!(w, "public dispatch(request: {request}): void;")?;
        write_doc(
            w,
            &["Route `effect`, the effect of the request `id`, to the `EffectHandler`."],
        )?;
        writeln!(w, "public dispatch(effect: {effect}, id: uint32): void;")?;
        write!(
            w,
            "public dispatch(target: {effect} | {request}, requestId?: uint32): void "
        )?;
        indent::block(w, |w| {
            write!(w, "if (requestId === undefined) ")?;
            indent::block(w, |w| {
                writeln!(w, "const request = target as {request};")?;
                writeln!(w, "this.dispatch(request.effect, request.id);")?;
                writeln!(w, "return;")
            })?;
            writeln!(w, "const id = requestId;")?;
            writeln!(w, "const effect = target as {effect};")?;
            write!(w, "switch (effect.kind) ")?;
            indent::block(w, |w| {
                for variant in &m.variants {
                    write!(w, r#"case "{}": "#, variant.name)?;
                    indent::block(w, |w| {
                        emit_arm(w, variant, &lower_camel(variant.name), config)?;
                        writeln!(w, "break;")
                    })?;
                }
                Ok(())
            })
        })
    })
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
            "this.handler.{method}(effect.value, id, (bytes) => this.resolve(id, bytes));"
        )?;
    } else if variant.is_stream() {
        write!(w, "this.handler.{method}(effect.value, ")?;
        indent::expr_block(w, |w| {
            write!(w, "send: (item) => ")?;
            indent::expr_block(w, |w| emit_resolve(w, "item", variant, config))?;
            writeln!(w, ",")
        })?;
        writeln!(w, ");")?;
    } else if variant.is_request() {
        write!(
            w,
            "void this.handler.{method}(effect.value).then((output) => "
        )?;
        indent::expr_block(w, |w| emit_resolve(w, "output", variant, config))?;
        writeln!(w, ");")?;
    } else if variant.render {
        writeln!(w, "this.handler.{method}?.(effect.value);")?;
    } else {
        writeln!(w, "this.handler.{method}(effect.value);")?;
    }

    Ok(())
}

fn emit_resolve(
    w: &mut dyn IndentWrite,
    value: &str,
    variant: &Variant<'_>,
    config: &CodeGeneratorConfig,
) -> io::Result<()> {
    writeln!(w, "const serializer = new BincodeSerializer();")?;
    if let Some(output) = &variant.output {
        write_serialize_value(w, value, output, config)?;
    }
    writeln!(w, "this.resolve(id, serializer.getBytes());")?;

    Ok(())
}

fn render_output(variant: &Variant<'_>, config: &CodeGeneratorConfig) -> String {
    variant
        .output
        .as_ref()
        .map_or_else(|| "void".to_string(), |format| render_type(format, config))
}
