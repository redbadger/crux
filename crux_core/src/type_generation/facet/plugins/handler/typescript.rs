//! TypeScript: `EffectSink`, the `EffectHandler` interface and
//! `EffectDispatcher`.

use std::io;

use facet_generate::generation::{
    CodeGeneratorConfig,
    bincode::typescript::write_serialize_value,
    indent::{self, IndentWrite},
    typescript::{render_type, write_doc},
};

use super::{super::Variant, super::lower_camel, Matched};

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
                    "{method}(operation: {operation}, requestId: number, resolve: (bytes: Uint8Array) => void): void;"
                )?;
            } else if variant.is_stream() {
                let output = render_output(variant, config);
                writeln!(
                    w,
                    "{method}(operation: {operation}, sink: EffectSink<{output}>): void;"
                )?;
            } else if variant.is_request() {
                let output = render_output(variant, config);
                writeln!(w, "{method}(operation: {operation}): Promise<{output}>;")?;
            } else if variant.render {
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
                writeln!(w, "{method}?(operation: {operation}): void;")?;
            } else {
                writeln!(w, "{method}(operation: {operation}): void;")?;
            }
        }
        Ok(())
    })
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
                "private readonly resolve: (id: number, bytes: Uint8Array) => void,"
            )
        })?;
        writeln!(w, ") {{}}")?;
        writeln!(w)?;
        // The module of the effect cannot import `Request`, which is in ROOT, so
        // the overload takes the shape of a request. A `Request` has that shape.
        let effect = m.name;
        let request = format!("{{ readonly id: number; readonly effect: {effect} }}");
        write_doc(
            w,
            &["Route `request` to the `EffectHandler`, and resolve it with its `id`."],
        )?;
        writeln!(w, "public dispatch(request: {request}): void;")?;
        write_doc(
            w,
            &["Route `effect`, the effect of the request `id`, to the `EffectHandler`."],
        )?;
        writeln!(w, "public dispatch(effect: {effect}, id: number): void;")?;
        write!(
            w,
            "public dispatch(target: {effect} | {request}, requestId?: number): void "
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
