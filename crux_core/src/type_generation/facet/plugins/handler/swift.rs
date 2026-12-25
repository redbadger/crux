//! Swift: `EffectSink`, the `EffectHandler` protocol and `EffectDispatcher`.

use std::io;

use facet_generate::{
    generation::{
        CodeGeneratorConfig,
        bincode::swift::write_serialize_value,
        indent::{self, IndentWrite},
        swift::{Swift, case_name, field_name, render_type, write_doc},
    },
    reflection::format::Format,
};

use super::{
    super::{Member, SWIFT_AVAILABILITY as AVAILABILITY, Variant, qualify_for_namespace},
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
    write!(w, "public struct EffectSink<Item>: Sendable ")?;
    indent::block(w, |w| {
        writeln!(w, "private let _send: @Sendable (Item) -> Void")?;
        writeln!(w)?;
        write!(
            w,
            "public init(_ send: @escaping @Sendable (Item) -> Void) "
        )?;
        indent::block(w, |w| writeln!(w, "self._send = send"))?;
        writeln!(w)?;
        write_doc(w, &["Send one item back to the core."])?;
        write!(w, "public func send(_ item: Item) ")?;
        indent::block(w, |w| writeln!(w, "self._send(item)"))
    })
}

fn emit_serialize_helper(w: &mut dyn IndentWrite) -> io::Result<()> {
    writeln!(w)?;
    write_doc(
        w,
        &[
            "Serializing an effect output cannot fail for any value the core can",
            "accept, so the dispatcher traps rather than making every handler",
            "method throw.",
        ],
    )?;
    write!(
        w,
        "private func serializeEffectOutput(_ body: (BincodeSerializer) throws -> Void) -> [UInt8] "
    )?;
    indent::block(w, |w| {
        writeln!(w, "let serializer = BincodeSerializer.init()")?;
        writeln!(w, "try! body(serializer)")?;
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
    writeln!(w, "{AVAILABILITY}")?;
    write!(w, "public protocol EffectHandler: Sendable ")?;
    indent::block(w, |w| {
        for variant in &m.variants {
            emit_requirement(w, variant, config)?;
        }
        Ok(())
    })?;

    emit_default_render(w, m, config)?;

    Ok(())
}

/// One requirement of a handler protocol. A requirement other than `render`
/// carries the doc comment of its operation.
fn emit_requirement(
    w: &mut dyn IndentWrite,
    variant: &Variant<'_>,
    config: &CodeGeneratorConfig,
) -> io::Result<()> {
    // `Core` handles the render operation, and its method has a doc of its
    // own, so only the other operations carry the operation's doc.
    if !variant.render {
        write_doc(w, variant.doc)?;
    }
    writeln!(w, "{}", signature(variant, config))
}

/// The signature of the handler method for `variant`.
fn signature(variant: &Variant<'_>, config: &CodeGeneratorConfig) -> String {
    let method = case_name(variant.name);
    let operation = render_type(variant.operation, config);
    if variant.is_legacy() {
        format!(
            "func {method}(_ operation: {operation}, requestId: UInt32, resolve: @escaping @Sendable ([UInt8]) -> Void)"
        )
    } else if variant.is_stream() {
        let output = render_output(variant, config);
        format!("func {method}(_ operation: {operation}, into sink: EffectSink<{output}>)")
    } else if variant.is_request() {
        let output = render_output(variant, config);
        format!("func {method}(_ operation: {operation}) async -> {output}")
    } else {
        format!("func {method}(_ operation: {operation})")
    }
}

/// The handler API when the app puts its effects into groups: one protocol
/// for each group, `EffectHandler` that refines them all and declares the
/// methods of the variants in no group, and `GroupedEffectHandler`.
///
/// `GroupedEffectHandler` is a protocol, not a type. It requires one property
/// for each group, and its extension forwards each method of a group to that
/// property. The app writes its own handler type that conforms to it, holds
/// the group handlers, and implements the other methods itself.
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
        writeln!(w, "{AVAILABILITY}")?;
        write!(w, "public protocol {}: Sendable ", member.handler())?;
        indent::block(w, |w| {
            for variant in &member.variants {
                emit_requirement(w, variant, config)?;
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
            "The methods of each group are in the group protocols that this",
            "protocol refines. To hold one handler for each group, conform to",
            "`GroupedEffectHandler`.",
        ],
    )?;
    writeln!(w, "{AVAILABILITY}")?;
    let handlers: Vec<String> = members.iter().map(Member::handler).collect();
    write!(
        w,
        "public protocol EffectHandler: Sendable, {} ",
        handlers.join(", ")
    )?;
    indent::block(w, |w| {
        for variant in m.ungrouped() {
            emit_requirement(w, variant, config)?;
        }
        Ok(())
    })?;

    emit_default_render(w, m, config)?;

    emit_grouped_protocol(w, members, config)
}

/// `GroupedEffectHandler`, with one property for each group, and its
/// extension, which forwards each method of a group to that property.
fn emit_grouped_protocol(
    w: &mut dyn IndentWrite,
    members: &[Member<'_>],
    config: &CodeGeneratorConfig,
) -> io::Result<()> {
    let first = members.first().map_or_else(String::new, |member| {
        format!(
            "let {}: any {}",
            field_name(&member.parameter()),
            member.handler()
        )
    });
    writeln!(w)?;
    write_doc(
        w,
        &[
            "An `EffectHandler` that holds one handler for each group. The",
            "extension forwards each method of a group to the handler of that",
            "group.",
            "",
            "Conform your handler type to this protocol. Give it one property for",
            "each group, with the protocol of the group as its type. For example:",
            &format!("`{first}`. Then implement the methods of the"),
            "effects in no group.",
        ],
    )?;
    writeln!(w, "{AVAILABILITY}")?;
    write!(w, "public protocol GroupedEffectHandler: EffectHandler ")?;
    indent::block(w, |w| {
        for member in members {
            writeln!(
                w,
                "var {}: any {} {{ get }}",
                field_name(&member.parameter()),
                member.handler()
            )?;
        }
        Ok(())
    })?;

    writeln!(w)?;
    writeln!(w, "{AVAILABILITY}")?;
    write!(w, "extension GroupedEffectHandler ")?;
    indent::block(w, |w| {
        let mut first_method = true;
        for member in members {
            let target = format!("self.{}", field_name(&member.parameter()));
            for variant in &member.variants {
                if !first_method {
                    writeln!(w)?;
                }
                first_method = false;
                write!(w, "public {} ", signature(variant, config))?;
                indent::block(w, |w| writeln!(w, "{}", forward(&target, variant)))?;
            }
        }
        Ok(())
    })
}

/// The call that forwards `variant` to the same method on `target`.
fn forward(target: &str, variant: &Variant<'_>) -> String {
    let method = case_name(variant.name);
    if variant.is_legacy() {
        format!("{target}.{method}(operation, requestId: requestId, resolve: resolve)")
    } else if variant.is_stream() {
        format!("{target}.{method}(operation, into: sink)")
    } else if variant.is_request() {
        format!("await {target}.{method}(operation)")
    } else {
        format!("{target}.{method}(operation)")
    }
}

/// `Core` handles the render variant itself, so a handler written for it never
/// implements that method.
fn emit_default_render(
    w: &mut dyn IndentWrite,
    m: &Matched<'_>,
    config: &CodeGeneratorConfig,
) -> io::Result<()> {
    let Some(variant) = m.render_variant() else {
        return Ok(());
    };
    let method = case_name(variant.name);
    let operation = render_type(variant.operation, config);

    writeln!(w)?;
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
    writeln!(w, "{AVAILABILITY}")?;
    write!(w, "extension EffectHandler ")?;
    indent::block(w, |w| {
        writeln!(w, "public func {method}(_ operation: {operation}) {{}}")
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
    writeln!(w, "{AVAILABILITY}")?;
    write!(w, "public struct EffectDispatcher: Sendable ")?;
    indent::block(w, |w| {
        writeln!(w, "private let handler: any EffectHandler")?;
        writeln!(
            w,
            "private let resolve: @Sendable (UInt32, [UInt8]) -> Void"
        )?;
        writeln!(w)?;
        write!(
            w,
            "public init(handler: any EffectHandler, resolve: @escaping @Sendable (UInt32, [UInt8]) -> Void) "
        )?;
        indent::block(w, |w| {
            writeln!(w, "self.handler = handler")?;
            writeln!(w, "self.resolve = resolve")
        })?;
        writeln!(w)?;
        write_doc(
            w,
            &["Route `effect`, the effect of the request `id`, to the `EffectHandler`."],
        )?;
        write!(w, "public func dispatch(_ effect: {}, id: UInt32) ", m.name)?;
        indent::block(w, |w| {
            writeln!(w, "let handler = self.handler")?;
            // A notification is never resolved, and Swift warns about an unused local.
            if m.variants
                .iter()
                .any(|v| v.is_legacy() || v.is_stream() || v.is_request())
            {
                writeln!(w, "let resolve = self.resolve")?;
            }
            write!(w, "switch effect ")?;
            indent::switch(w, |w| {
                for variant in &m.variants {
                    let case = case_name(variant.name);
                    indent::case(w, format_args!(".{case}(let operation)"), |w| {
                        emit_arm(w, variant, &case, config)
                    })?;
                }
                Ok(())
            })
        })
    })
}

/// The `dispatch(request)` entry point, as an extension of `EffectDispatcher`
/// in the module of `Request`.
pub(super) fn emit_dispatch_request(
    w: &mut dyn IndentWrite,
    m: &Matched<'_>,
    config: &CodeGeneratorConfig,
) -> io::Result<()> {
    let dispatcher =
        qualify_for_namespace::<Swift>("EffectDispatcher", m.namespace, config, render_type);

    writeln!(w)?;
    writeln!(w, "{AVAILABILITY}")?;
    write!(w, "extension {dispatcher} ")?;
    indent::block(w, |w| {
        write_doc(
            w,
            &["Route `request` to the `EffectHandler`, and resolve it with its `id`."],
        )?;
        write!(w, "public func dispatch(_ request: Request) ")?;
        indent::block(w, |w| {
            writeln!(w, "dispatch(request.effect, id: request.id)")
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
        write!(w, "handler.{method}(operation, requestId: id) ")?;
        indent::lambda(w, "bytes in", |w| writeln!(w, "resolve(id, bytes)"))?;
        writeln!(w)?;
    } else if variant.is_stream() {
        write!(w, "handler.{method}(operation, into: EffectSink ")?;
        indent::lambda(w, "item in", |w| emit_resolve(w, "item", variant, config))?;
        writeln!(w, ")")?;
    } else if variant.is_request() {
        write!(w, "Task ")?;
        indent::block(w, |w| {
            if matches!(variant.output, Some(Format::Unit)) {
                writeln!(w, "await handler.{method}(operation)")?;
                emit_resolve(w, "()", variant, config)
            } else {
                writeln!(w, "let output = await handler.{method}(operation)")?;
                emit_resolve(w, "output", variant, config)
            }
        })?;
    } else {
        writeln!(w, "handler.{method}(operation)")?;
    }

    Ok(())
}

fn emit_resolve(
    w: &mut dyn IndentWrite,
    value: &str,
    variant: &Variant<'_>,
    config: &CodeGeneratorConfig,
) -> io::Result<()> {
    write!(w, "resolve(id, serializeEffectOutput ")?;
    indent::lambda(w, "serializer in", |w| {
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
