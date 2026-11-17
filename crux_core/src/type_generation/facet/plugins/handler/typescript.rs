//! TypeScript: `EffectSink`, the `EffectHandler` interface and
//! `EffectDispatcher`.

use std::io;

use facet_generate::generation::{
    CodeGeneratorConfig,
    bincode::typescript::write_serialize_value,
    indent::IndentWrite,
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
    writeln!(w, "export interface EffectSink<T> {{")?;
    w.indent();
    writeln!(w, "send(item: T): void;")?;
    w.unindent();
    writeln!(w, "}}")?;

    Ok(())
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
    writeln!(w, "export interface EffectHandler {{")?;
    w.indent();
    for variant in &m.variants {
        emit_method(w, variant, config)?;
    }
    w.unindent();
    writeln!(w, "}}")?;

    Ok(())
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
        writeln!(w, "export interface {} {{", member.handler())?;
        w.indent();
        for variant in &member.variants {
            emit_method(w, variant, config)?;
        }
        w.unindent();
        writeln!(w, "}}")?;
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
    writeln!(
        w,
        "export interface EffectHandler extends {} {{",
        handlers.join(", ")
    )?;
    w.indent();
    for variant in m.ungrouped() {
        emit_method(w, variant, config)?;
    }
    w.unindent();
    writeln!(w, "}}")?;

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
    w.indent();
    let groups: Vec<String> = members
        .iter()
        .map(|member| format!("{}: {}", member.parameter(), member.handler()))
        .collect();
    writeln!(w, "groups: {{ {} }},", groups.join("; "))?;
    let names: Vec<String> = render
        .into_iter()
        .chain(ungrouped.iter().copied())
        .map(|variant| format!(r#""{}""#, lower_camel(variant.name)))
        .collect();
    if !ungrouped.is_empty() {
        writeln!(w, "ungrouped: Pick<EffectHandler, {}>,", names.join(" | "))?;
    } else if !names.is_empty() {
        writeln!(w, "ungrouped?: Pick<EffectHandler, {}>,", names.join(" | "))?;
    }
    w.unindent();
    writeln!(w, "): EffectHandler {{")?;
    w.indent();
    writeln!(w, "return {{")?;
    w.indent();
    if let Some(render) = render {
        // The method of `ungrouped` is called on `ungrouped`, so `this` is
        // `ungrouped` in it, as in the other forwarders.
        let method = lower_camel(render.name);
        let target = if ungrouped.is_empty() {
            "ungrouped?."
        } else {
            "ungrouped."
        };
        writeln!(w, "{} {{", signature(render, config))?;
        w.indent();
        writeln!(w, "{target}{method}?.(operation);")?;
        w.unindent();
        writeln!(w, "}},")?;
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
    w.unindent();
    writeln!(w, "}};")?;
    w.unindent();
    writeln!(w, "}}")?;

    Ok(())
}

/// One method of the object that `groupedEffectHandler` returns. It calls the
/// same method on `target`, so `this` is `target` in that method.
fn emit_forwarder(
    w: &mut dyn IndentWrite,
    target: &str,
    variant: &Variant<'_>,
    config: &CodeGeneratorConfig,
) -> io::Result<()> {
    writeln!(w, "{} {{", signature(variant, config))?;
    w.indent();
    writeln!(w, "{}", forward(target, variant))?;
    w.unindent();
    writeln!(w, "}},")?;

    Ok(())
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
    writeln!(w, "export class EffectDispatcher {{")?;
    w.indent();
    writeln!(w, "constructor(")?;
    w.indent();
    writeln!(w, "private readonly handler: EffectHandler,")?;
    writeln!(
        w,
        "private readonly resolve: (id: uint32, bytes: Uint8Array) => void,"
    )?;
    w.unindent();
    writeln!(w, ") {{}}")?;
    writeln!(w)?;
    writeln!(w, "public dispatch(request: Request): void {{")?;
    w.indent();
    writeln!(w, "const id = request.id;")?;
    writeln!(w, "const effect = request.effect;")?;
    writeln!(w, "switch (effect.kind) {{")?;
    w.indent();
    for variant in &m.variants {
        writeln!(w, r#"case "{}": {{"#, variant.name)?;
        w.indent();
        emit_arm(w, variant, &lower_camel(variant.name), config)?;
        writeln!(w, "break;")?;
        w.unindent();
        writeln!(w, "}}")?;
    }
    w.unindent();
    writeln!(w, "}}")?;
    w.unindent();
    writeln!(w, "}}")?;
    w.unindent();
    writeln!(w, "}}")?;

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
            "this.handler.{method}(effect.value, id, (bytes) => this.resolve(id, bytes));"
        )?;
    } else if variant.is_stream() {
        writeln!(w, "this.handler.{method}(effect.value, {{")?;
        w.indent();
        writeln!(w, "send: (item) => {{")?;
        w.indent();
        emit_resolve(w, "item", variant, config)?;
        w.unindent();
        writeln!(w, "}},")?;
        w.unindent();
        writeln!(w, "}});")?;
    } else if variant.is_request() {
        writeln!(
            w,
            "void this.handler.{method}(effect.value).then((output) => {{"
        )?;
        w.indent();
        emit_resolve(w, "output", variant, config)?;
        w.unindent();
        writeln!(w, "}});")?;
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
