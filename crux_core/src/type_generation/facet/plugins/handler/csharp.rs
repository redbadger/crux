//! C#: `IEffectSink`, the `IEffectHandler` interface and `EffectDispatcher`.

use std::io;

use facet_generate::generation::{
    CodeGeneratorConfig,
    bincode::csharp::write_serialize_value,
    csharp::{
        CSharp, escape_identifier, namespace_name, render_type, type_name, variant_property_name,
        variant_record_name, write_doc,
    },
    indent::{self, IndentWrite},
};

use super::{
    super::{Member, Variant, lower_camel, qualify_for_namespace},
    CSHARP_DISPATCH_EXTENSIONS, Matched,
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
    writeln!(w, "/// <summary>")?;
    writeln!(
        w,
        "/// Receives the items of a streaming effect. Every item sent"
    )?;
    writeln!(
        w,
        "/// is one resolution of the request that started the stream."
    )?;
    writeln!(w, "/// </summary>")?;
    writeln!(w, "public interface IEffectSink<in T>")?;
    indent::block(w, |w| writeln!(w, "void Send(T item);"))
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
    emit_handler_summary(w, m, &[])?;
    writeln!(w, "public interface IEffectHandler")?;
    indent::block(w, |w| {
        for variant in &m.variants {
            emit_method(w, variant, config)?;
        }
        Ok(())
    })
}

/// The doc comment of `IEffectHandler`, with extra lines when the methods
/// are in the group interfaces.
fn emit_handler_summary(
    w: &mut dyn IndentWrite,
    m: &Matched<'_>,
    extra: &[&str],
) -> io::Result<()> {
    writeln!(w, "/// <summary>")?;
    writeln!(
        w,
        "/// Handles every effect <c>{}</c> can carry.",
        type_name(m.name)
    )?;
    writeln!(w, "///")?;
    writeln!(
        w,
        "/// <c>EffectDispatcher</c> resolves each request for you, so there is"
    )?;
    writeln!(
        w,
        "/// no <c>resolve</c> to call at the wrong time or with the wrong bytes."
    )?;
    if !extra.is_empty() {
        writeln!(w, "///")?;
    }
    for line in extra {
        writeln!(w, "/// {line}")?;
    }
    writeln!(w, "/// </summary>")
}

/// One method of a handler interface. A method other than `Render` carries
/// the doc comment of its operation, and `Render` does nothing by default.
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
        let method = escape_identifier(variant.name);
        let operation = render_type(variant.operation, config);
        writeln!(w, "/// <summary>")?;
        writeln!(
            w,
            "/// <c>Core</c> handles <c>{}</c> itself, so this does nothing;",
            variant.name
        )?;
        writeln!(
            w,
            "/// implement it only if you drive <c>EffectDispatcher</c> yourself."
        )?;
        writeln!(w, "/// </summary>")?;
        writeln!(w, "void {method}({operation} operation) {{ }}")?;
    } else {
        writeln!(w, "{};", signature(variant, config))?;
    }

    Ok(())
}

/// The signature of the handler method for `variant`, without the `;` of an
/// interface member.
fn signature(variant: &Variant<'_>, config: &CodeGeneratorConfig) -> String {
    signature_of(&escape_identifier(variant.name), variant, config)
}

/// The signature of an explicit implementation of the handler method for
/// `variant`, which is a member of `interface`.
fn explicit_signature(
    interface: &str,
    variant: &Variant<'_>,
    config: &CodeGeneratorConfig,
) -> String {
    let method = format!("{interface}.{}", escape_identifier(variant.name));
    signature_of(&method, variant, config)
}

/// The signature of the handler method for `variant`, with the method name
/// `method`.
fn signature_of(method: &str, variant: &Variant<'_>, config: &CodeGeneratorConfig) -> String {
    let operation = render_type(variant.operation, config);
    if variant.is_legacy() {
        format!("void {method}({operation} operation, uint requestId, Action<byte[]> resolve)")
    } else if variant.is_stream() {
        let output = render_output(variant, config);
        format!("void {method}({operation} operation, IEffectSink<{output}> sink)")
    } else if variant.is_request() {
        let output = render_output(variant, config);
        format!("Task<{output}> {method}({operation} operation)")
    } else {
        format!("void {method}({operation} operation)")
    }
}

/// The handler API when the app puts its effects into groups: one interface
/// for each group, `IEffectHandler` that inherits them all and declares the
/// methods of the variants in no group, and `IGroupedEffectHandler`.
///
/// `IGroupedEffectHandler` requires one property for each group, and has a
/// default implementation of each method of a group that forwards to that
/// property. The app writes its own handler class that implements it. The
/// generated `Core` calls the handler through `IEffectHandler`, so the default
/// implementations apply.
fn emit_grouped_handler(
    w: &mut dyn IndentWrite,
    m: &Matched<'_>,
    members: &[Member<'_>],
    config: &CodeGeneratorConfig,
) -> io::Result<()> {
    for member in members {
        writeln!(w)?;
        writeln!(w, "/// <summary>")?;
        writeln!(
            w,
            "/// Handles the effects of <c>{}</c> in the <c>{}</c> group.",
            type_name(m.name),
            member.name
        )?;
        writeln!(w, "/// </summary>")?;
        writeln!(w, "public interface I{}", member.handler())?;
        indent::block(w, |w| {
            for variant in &member.variants {
                emit_method(w, variant, config)?;
            }
            Ok(())
        })?;
    }

    writeln!(w)?;
    emit_handler_summary(
        w,
        m,
        &[
            "The methods of each group are in the group interfaces that this",
            "interface inherits. To hold one handler for each group, implement",
            "<c>IGroupedEffectHandler</c>.",
        ],
    )?;
    let handlers: Vec<String> = members
        .iter()
        .map(|member| format!("I{}", member.handler()))
        .collect();
    writeln!(
        w,
        "public interface IEffectHandler : {}",
        handlers.join(", ")
    )?;
    indent::block(w, |w| {
        for variant in m.ungrouped() {
            emit_method(w, variant, config)?;
        }
        Ok(())
    })?;

    emit_grouped_interface(w, m, members, config)
}

/// The name of the property that holds the handler of `member`.
fn property(member: &Member<'_>) -> String {
    escape_identifier(member.name).into_owned()
}

/// `IGroupedEffectHandler`, which forwards each method of a group to the
/// property for that group.
///
/// A property hides a method of `IEffectHandler` with the same name, so such
/// a property is declared `new`. Each forwarding method is an explicit
/// implementation of the member of its group interface, so it cannot clash
/// with a property.
fn emit_grouped_interface(
    w: &mut dyn IndentWrite,
    m: &Matched<'_>,
    members: &[Member<'_>],
    config: &CodeGeneratorConfig,
) -> io::Result<()> {
    writeln!(w)?;
    writeln!(w, "/// <summary>")?;
    writeln!(
        w,
        "/// An <c>IEffectHandler</c> that holds one handler for each group. Each"
    )?;
    writeln!(
        w,
        "/// method of a group forwards to the handler of that group."
    )?;
    writeln!(w, "///")?;
    writeln!(
        w,
        "/// Implement this interface in your handler class. Give the class one"
    )?;
    writeln!(
        w,
        "/// property for each group, and implement the methods of the effects in"
    )?;
    writeln!(w, "/// no group.")?;
    writeln!(w, "/// </summary>")?;
    writeln!(w, "public interface IGroupedEffectHandler : IEffectHandler")?;
    indent::block(w, |w| {
        for member in members {
            let hides = m.variants.iter().any(|variant| variant.name == member.name);
            let modifier = if hides { "new " } else { "" };
            writeln!(
                w,
                "{modifier}I{} {} {{ get; }}",
                member.handler(),
                property(member)
            )?;
        }
        for member in members {
            let target = property(member);
            for variant in &member.variants {
                writeln!(w)?;
                writeln!(
                    w,
                    "{} => {};",
                    explicit_signature(&format!("I{}", member.handler()), variant, config),
                    forward(&target, variant)
                )?;
            }
        }
        Ok(())
    })
}

/// The call that forwards `variant` to the same method on `target`.
fn forward(target: &str, variant: &Variant<'_>) -> String {
    let method = escape_identifier(variant.name);
    if variant.is_legacy() {
        format!("{target}.{method}(operation, requestId, resolve)")
    } else if variant.is_stream() {
        format!("{target}.{method}(operation, sink)")
    } else {
        format!("{target}.{method}(operation)")
    }
}

fn emit_dispatcher(
    w: &mut dyn IndentWrite,
    m: &Matched<'_>,
    config: &CodeGeneratorConfig,
) -> io::Result<()> {
    let ns = &namespace_name(config.module_name());
    let effect = type_name(m.name);

    writeln!(w)?;
    writeln!(w, "/// <summary>")?;
    writeln!(
        w,
        "/// Routes each request to an <c>IEffectHandler</c> and resolves it for"
    )?;
    writeln!(
        w,
        "/// you: never for a notification, once for a request, once per item"
    )?;
    writeln!(w, "/// for a stream.")?;
    writeln!(w, "/// </summary>")?;
    writeln!(w, "public sealed class EffectDispatcher")?;
    indent::block(w, |w| {
        writeln!(w, "private readonly IEffectHandler _handler;")?;
        writeln!(w, "private readonly Action<uint, byte[]> _resolve;")?;
        writeln!(w)?;
        writeln!(
            w,
            "public EffectDispatcher(IEffectHandler handler, Action<uint, byte[]> resolve)"
        )?;
        indent::block(w, |w| {
            writeln!(w, "_handler = handler;")?;
            writeln!(w, "_resolve = resolve;")
        })?;
        writeln!(w)?;
        writeln!(w, "/// <summary>")?;
        writeln!(
            w,
            "/// Routes <paramref name=\"effect\"/>, the effect of the request"
        )?;
        writeln!(
            w,
            "/// <paramref name=\"id\"/>, to the <c>IEffectHandler</c>."
        )?;
        writeln!(w, "/// </summary>")?;
        writeln!(w, "public void Dispatch({ns}.{effect} effect, uint id)")?;
        indent::block(w, |w| {
            writeln!(w, "switch (effect)")?;
            indent::block(w, |w| {
                for variant in &m.variants {
                    let binding = arm_binding(variant.name);
                    let record = variant_record_name(m.name, variant.name);
                    let operation = format!(
                        "{binding}.{}",
                        variant_property_name(m.name, variant.name, "value")
                    );
                    indent::case(w, format_args!("{ns}.{effect}.{record} {binding}"), |w| {
                        emit_arm(w, variant, &operation, config)?;
                        writeln!(w, "break;")
                    })?;
                }
                Ok(())
            })
        })?;

        // Request variants are dispatched through a private async method so that
        // `Dispatch` itself stays synchronous.
        for variant in &m.variants {
            if variant.is_request() {
                emit_async_helper(w, variant, config)?;
            }
        }

        emit_delegate_sink(w)
    })
}

/// The variable name for the record of `variant` in a `case` of `Dispatch`.
///
/// The name is `variant` in `lowerCamelCase`. `effect` and `id` get a trailing
/// underscore, because `Dispatch` has parameters with those names.
fn arm_binding(variant: &str) -> String {
    let binding = escape_identifier(&lower_camel(variant)).into_owned();
    if binding == "effect" || binding == "id" {
        format!("{binding}_")
    } else {
        binding
    }
}

/// The `Dispatch(request)` entry point, as an extension method of
/// `EffectDispatcher` in the namespace of `Request`.
pub(super) fn emit_dispatch_request(
    w: &mut dyn IndentWrite,
    m: &Matched<'_>,
    config: &CodeGeneratorConfig,
) -> io::Result<()> {
    let ns = &namespace_name(config.module_name());
    let dispatcher =
        qualify_for_namespace::<CSharp>("EffectDispatcher", m.namespace, config, render_type);

    writeln!(w)?;
    writeln!(w, "/// <summary>")?;
    writeln!(
        w,
        "/// The <c>Dispatch(request)</c> entry point of <c>EffectDispatcher</c>."
    )?;
    writeln!(w, "/// </summary>")?;
    writeln!(w, "public static class {CSHARP_DISPATCH_EXTENSIONS}")?;
    indent::block(w, |w| {
        writeln!(w, "/// <summary>")?;
        writeln!(
            w,
            "/// Routes <paramref name=\"request\"/> to the <c>IEffectHandler</c>, and"
        )?;
        writeln!(w, "/// resolves it with its <c>Id</c>.")?;
        writeln!(w, "/// </summary>")?;
        writeln!(
            w,
            "public static void Dispatch(this {dispatcher} dispatcher, {ns}.Request request)"
        )?;
        indent::block(w, |w| {
            writeln!(w, "dispatcher.Dispatch(request.Effect, request.Id);")
        })
    })
}

fn emit_arm(
    w: &mut dyn IndentWrite,
    variant: &Variant<'_>,
    operation: &str,
    config: &CodeGeneratorConfig,
) -> io::Result<()> {
    let method = escape_identifier(variant.name);

    if variant.is_legacy() {
        writeln!(
            w,
            "_handler.{method}({operation}, id, bytes => _resolve(id, bytes));"
        )?;
    } else if variant.is_stream() {
        let output = render_output(variant, config);
        writeln!(
            w,
            "_handler.{method}({operation}, new DelegateEffectSink<{output}>(item =>"
        )?;
        indent::expr_block(w, |w| emit_resolve(w, "item", variant, config))?;
        writeln!(w, "));")?;
    } else if variant.is_request() {
        writeln!(w, "_ = Dispatch{}({operation}, id);", variant.name)?;
    } else {
        writeln!(w, "_handler.{method}({operation});")?;
    }

    Ok(())
}

fn emit_async_helper(
    w: &mut dyn IndentWrite,
    variant: &Variant<'_>,
    config: &CodeGeneratorConfig,
) -> io::Result<()> {
    let method = escape_identifier(variant.name);
    let operation = render_type(variant.operation, config);

    writeln!(w)?;
    writeln!(
        w,
        "private async Task Dispatch{}({operation} operation, uint id)",
        variant.name
    )?;
    indent::block(w, |w| {
        writeln!(w, "var output = await _handler.{method}(operation);")?;
        emit_resolve(w, "output", variant, config)
    })
}

fn emit_resolve(
    w: &mut dyn IndentWrite,
    value: &str,
    variant: &Variant<'_>,
    config: &CodeGeneratorConfig,
) -> io::Result<()> {
    writeln!(w, "var serializer = new BincodeSerializer();")?;
    if let Some(output) = &variant.output {
        write_serialize_value(w, value, output, config)?;
    }
    writeln!(w, "_resolve(id, serializer.GetBytes());")?;

    Ok(())
}

/// C# has no anonymous interface implementations, so a stream's sink is a
/// small adapter over a delegate.
fn emit_delegate_sink(w: &mut dyn IndentWrite) -> io::Result<()> {
    writeln!(w)?;
    writeln!(
        w,
        "private sealed class DelegateEffectSink<T> : IEffectSink<T>"
    )?;
    indent::block(w, |w| {
        writeln!(w, "private readonly Action<T> _send;")?;
        writeln!(w)?;
        writeln!(w, "public DelegateEffectSink(Action<T> send)")?;
        indent::block(w, |w| writeln!(w, "_send = send;"))?;
        writeln!(w)?;
        writeln!(w, "public void Send(T item)")?;
        indent::block(w, |w| writeln!(w, "_send(item);"))
    })
}

fn render_output(variant: &Variant<'_>, config: &CodeGeneratorConfig) -> String {
    variant.output.as_ref().map_or_else(
        || "object".to_string(),
        |format| render_type(format, config),
    )
}
