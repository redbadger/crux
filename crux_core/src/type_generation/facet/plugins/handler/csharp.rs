//! C#: `IEffectSink`, the `IEffectHandler` interface and `EffectDispatcher`.

use std::io;

use facet_generate::{
    generation::{
        CodeGeneratorConfig,
        bincode::csharp::write_serialize_value,
        code::{Code, code},
        csharp::{CSharp, code, render_type},
        indent::IndentWrite,
    },
    reflection::format::Namespace,
};

use super::{
    super::{Member, Variant, qualify_for_namespace},
    CSHARP_DISPATCH_EXTENSIONS, Matched,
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
        inherited_handler(m, &members, config)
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
        /// <summary>
        /// Receives the items of a streaming effect. Every item sent
        /// is one resolution of the request that started the stream.
        /// </summary>
        public interface IEffectSink<in T>
        {
            void Send(T item);
        }
    }
}

fn handler(m: &Matched<'_>, config: &CodeGeneratorConfig) -> Code {
    let effect = code::type_name(m.name);
    let methods: Vec<Code> = m.variants.iter().map(|v| method(v, config)).collect();

    code! {
        /// <summary>
        /// Handles every effect <c>«effect»</c> can carry.
        ///
        /// <c>EffectDispatcher</c> resolves each request for you, so there is
        /// no <c>resolve</c> to call at the wrong time or with the wrong bytes.
        /// </summary>
        public interface IEffectHandler
        {
            $methods
        }
    }
}

/// The handler API when the app puts its effects into groups: one interface
/// for each group, and `IEffectHandler`, which inherits them all and declares
/// the methods of the variants in no group.
fn inherited_handler(
    m: &Matched<'_>,
    members: &[Member<'_>],
    config: &CodeGeneratorConfig,
) -> Code {
    let effect = code::type_name(m.name);
    let groups: Vec<Code> = members
        .iter()
        .map(|member| {
            let group = Code::raw(member.name);
            let interface = interface(member);
            let methods: Vec<Code> = member.variants.iter().map(|v| method(v, config)).collect();
            code! {
                /// <summary>
                /// Handles the effects of <c>«effect»</c> in the <c>«group»</c> group.
                /// </summary>
                public interface $interface
                {
                    $methods
                }
            }
        })
        .collect();
    let interfaces: Vec<Code> = members.iter().map(interface).collect();
    let methods: Vec<Code> = m.ungrouped().map(|v| method(v, config)).collect();

    code! {
        $(groups "\n\n")

        /// <summary>
        /// Handles every effect <c>«effect»</c> can carry.
        ///
        /// <c>EffectDispatcher</c> resolves each request for you, so there is
        /// no <c>resolve</c> to call at the wrong time or with the wrong bytes.
        ///
        /// The methods of each group are in the group interfaces that this
        /// interface inherits. To hold one handler for each group, implement
        /// <c>IGroupedEffectHandler</c>.
        /// </summary>
        public interface IEffectHandler : $(interfaces ", ")
        {
            $methods
        }
    }
}

/// `IGroupedEffectHandler`, which requires one property for each group, and has
/// a default implementation of each method of a group that forwards to that
/// property. The app writes its own handler class that implements it. The
/// generated `Core` calls the handler through `IEffectHandler`, so the default
/// implementations apply.
///
/// A property hides a method of `IEffectHandler` with the same name, so such
/// a property is declared `new`. Each forwarding method is an explicit
/// implementation of the member of its group interface, so it cannot clash
/// with a property.
fn grouped_handler(m: &Matched<'_>, members: &[Member<'_>], config: &CodeGeneratorConfig) -> Code {
    let properties: Vec<Code> = members
        .iter()
        .map(|member| {
            let interface = interface(member);
            let property = property(member);
            if m.variants.iter().any(|v| v.name == member.name) {
                code! { new $interface $property { get; } }
            } else {
                code! { $interface $property { get; } }
            }
        })
        .collect();
    let forwarders: Vec<Code> = members
        .iter()
        .flat_map(|member| member.variants.iter().map(|v| forwarder(member, v, config)))
        .collect();

    code! {
        /// <summary>
        /// An <c>IEffectHandler</c> that holds one handler for each group. Each
        /// method of a group forwards to the handler of that group.
        ///
        /// Implement this interface in your handler class. Give the class one
        /// property for each group, and implement the methods of the effects in
        /// no group.
        /// </summary>
        public interface IGroupedEffectHandler : IEffectHandler
        {
            $properties

            $(forwarders "\n\n")
        }
    }
}

/// The method for `variant` that calls the same method on the handler of its
/// group, `member`.
fn forwarder(member: &Member<'_>, variant: &Variant<'_>, config: &CodeGeneratorConfig) -> Code {
    let interface = interface(member);
    let property = property(member);
    let method = method_name(variant);
    let signature = signature(&code! { $interface.$method }, variant, config);

    match variant.kind {
        None => code! { $signature => $property.$method(operation, requestId, resolve); },
        Some(OperationKind::Stream) => code! { $signature => $property.$method(operation, sink); },
        Some(OperationKind::Request | OperationKind::Notify) => {
            code! { $signature => $property.$method(operation); }
        }
    }
}

/// The name of the interface of `member`.
fn interface(member: &Member<'_>) -> Code {
    Code::raw(format!("I{}", member.handler()))
}

/// The name of the property that holds the handler of `member`.
fn property(member: &Member<'_>) -> Code {
    code::escape_identifier(member.name)
}

/// The method of a handler interface for `variant`.
fn method(variant: &Variant<'_>, config: &CodeGeneratorConfig) -> Code {
    let signature = signature(&method_name(variant), variant, config);

    if variant.render && variant.kind == Some(OperationKind::Notify) {
        // `Core` handles the render operation, so its method has a doc of its own.
        let name = Code::raw(variant.name);
        return code! {
            /// <summary>
            /// <c>Core</c> handles <c>«name»</c> itself, so this does nothing;
            /// implement it only if you drive <c>EffectDispatcher</c> yourself.
            /// </summary>
            $signature { }
        };
    }

    let doc = code::doc(variant.doc);
    code! {
        $doc
        $signature;
    }
}

/// The signature of the handler method for `variant`, with the method name
/// `method`.
fn signature(method: &Code, variant: &Variant<'_>, config: &CodeGeneratorConfig) -> Code {
    let operation = code::render_type(variant.operation, config);

    match variant.kind {
        None => code! {
            void $method($operation operation, uint requestId, Action<byte[]> resolve)
        },
        Some(OperationKind::Stream) => {
            let output = output_type(variant, config);
            code! { void $method($operation operation, IEffectSink<$output> sink) }
        }
        Some(OperationKind::Request) => {
            let output = output_type(variant, config);
            code! { Task<$output> $method($operation operation) }
        }
        Some(OperationKind::Notify) => code! { void $method($operation operation) },
    }
}

fn dispatcher(m: &Matched<'_>, config: &CodeGeneratorConfig) -> io::Result<Code> {
    let ns = code::namespace_name(config.module_name());
    let effect = code::type_name(m.name);
    let cases = m
        .variants
        .iter()
        .map(|v| case(m, v, config))
        .collect::<io::Result<Vec<Code>>>()?;
    // Request variants are dispatched through a private async method so that
    // `Dispatch` itself stays synchronous.
    let async_helpers = m
        .variants
        .iter()
        .filter(|v| v.kind == Some(OperationKind::Request))
        .map(|v| async_helper(v, config))
        .collect::<io::Result<Vec<Code>>>()?;
    let delegate_sink = delegate_sink();

    Ok(code! {
        /// <summary>
        /// Routes each request to an <c>IEffectHandler</c> and resolves it for
        /// you: never for a notification, once for a request, once per item
        /// for a stream.
        /// </summary>
        public sealed class EffectDispatcher
        {
            private readonly IEffectHandler _handler;
            private readonly Action<uint, byte[]> _resolve;

            public EffectDispatcher(IEffectHandler handler, Action<uint, byte[]> resolve)
            {
                _handler = handler;
                _resolve = resolve;
            }

            /// <summary>
            /// Routes <paramref name="effect"/>, the effect of the request
            /// <paramref name="id"/>, to the <c>IEffectHandler</c>.
            /// </summary>
            public void Dispatch($ns.$effect effect, uint id)
            {
                switch (effect)
                {
                    $cases
                }
            }

            $(async_helpers "\n\n")

            $delegate_sink
        }
    })
}

/// The `Dispatch(request)` entry point, as an extension method of
/// `EffectDispatcher` in the namespace of `Request`.
pub(super) fn emit_dispatch_request(
    w: &mut dyn IndentWrite,
    namespace: &Namespace,
    config: &CodeGeneratorConfig,
) -> io::Result<()> {
    let ns = code::namespace_name(config.module_name());
    let extensions = Code::raw(CSHARP_DISPATCH_EXTENSIONS);
    let dispatcher = Code::raw(qualify_for_namespace::<CSharp>(
        "EffectDispatcher",
        namespace,
        config,
        render_type,
    ));

    code! {

        /// <summary>
        /// The <c>Dispatch(request)</c> entry point of <c>EffectDispatcher</c>.
        /// </summary>
        public static class $extensions
        {
            /// <summary>
            /// Routes <paramref name="request"/> to the <c>IEffectHandler</c>, and
            /// resolves it with its <c>Id</c>.
            /// </summary>
            public static void Dispatch(this $dispatcher dispatcher, $ns.Request request)
            {
                dispatcher.Dispatch(request.Effect, request.Id);
            }
        }
    }
    .write(w)
}

/// The `case` of the dispatcher for `variant`.
fn case(m: &Matched<'_>, variant: &Variant<'_>, config: &CodeGeneratorConfig) -> io::Result<Code> {
    let ns = code::namespace_name(config.module_name());
    let effect = code::type_name(m.name);
    let record = code::variant_record_name(m.name, variant.name);
    let property = code::variant_property_name(m.name, variant.name, "value");
    let call = call(variant, &code! { variant.$property }, config)?;

    // The variable is `variant`, not a name from the Rust variant. Such a name can
    // collide with a parameter, or be `when`, which starts a guard.
    Ok(code! {
        case $ns.$effect.$record variant:
            $call
            break;
    })
}

/// The call of the handler method for `variant`, with the expression
/// `operation` as its argument.
fn call(variant: &Variant<'_>, operation: &Code, config: &CodeGeneratorConfig) -> io::Result<Code> {
    let method = method_name(variant);

    Ok(match variant.kind {
        None => code! { _handler.$method($operation, id, bytes => _resolve(id, bytes)); },
        Some(OperationKind::Stream) => {
            let output = output_type(variant, config);
            let resolve = resolve("item", variant, config)?;
            code! {
                _handler.$method($operation, new DelegateEffectSink<$output>(item =>
                {
                    $resolve
                }));
            }
        }
        Some(OperationKind::Request) => {
            let name = Code::raw(variant.name);
            code! { _ = Dispatch$name($operation, id); }
        }
        Some(OperationKind::Notify) => code! { _handler.$method($operation); },
    })
}

/// The method that waits for the output of the request `variant`.
fn async_helper(variant: &Variant<'_>, config: &CodeGeneratorConfig) -> io::Result<Code> {
    let name = Code::raw(variant.name);
    let method = method_name(variant);
    let operation = code::render_type(variant.operation, config);
    let resolve = resolve("output", variant, config)?;

    Ok(code! {
        private async Task Dispatch$name($operation operation, uint id)
        {
            var output = await _handler.$method(operation);
            $resolve
        }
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
        var serializer = new BincodeSerializer();
        $serialize
        _resolve(id, serializer.GetBytes());
    })
}

/// C# has no anonymous interface implementations, so a stream's sink is a
/// small adapter over a delegate.
fn delegate_sink() -> Code {
    code! {
        private sealed class DelegateEffectSink<T> : IEffectSink<T>
        {
            private readonly Action<T> _send;

            public DelegateEffectSink(Action<T> send)
            {
                _send = send;
            }

            public void Send(T item)
            {
                _send(item);
            }
        }
    }
}

fn method_name(variant: &Variant<'_>) -> Code {
    code::escape_identifier(variant.name)
}

fn output_type(variant: &Variant<'_>, config: &CodeGeneratorConfig) -> Code {
    variant.output.as_ref().map_or_else(
        || Code::raw("object"),
        |format| code::render_type(format, config),
    )
}
