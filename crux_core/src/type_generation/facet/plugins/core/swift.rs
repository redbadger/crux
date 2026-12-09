//! Swift: the `CoreBridge` protocol and the `Core` class.

use std::io;

use facet_generate::{
    generation::{
        CodeGeneratorConfig,
        indent::{self, IndentWrite},
        swift::{Swift, case_name, render_type, write_doc},
    },
    reflection::format::Format,
};

use super::{
    super::{Matched, SWIFT_OBSERVABLE_AVAILABILITY as AVAILABILITY, qualify_for_namespace},
    AppMeta, BoltFfi, render,
};
use crate::type_generation::facet::SwiftFfi;

/// `app` names the event and view model in the emitter's spelling, as the
/// formats in `m` are.
///
/// SPIKE: nested effects. `nested_renders` holds the paths of Rust variant
/// identifiers to the render variants of the nested effects, for example
/// `["Account", "Render"]`. `Core` treats each one as a render.
pub(super) fn emit(
    w: &mut dyn IndentWrite,
    m: &Matched<'_>,
    nested_renders: &[Vec<&str>],
    app: &AppMeta,
    config: &CodeGeneratorConfig,
    ffi: Option<&BoltFfi>,
) -> io::Result<()> {
    emit_bridge(w)?;
    // The convenience initializer is only correct when `FfiBridge` is written
    // beside the module, which is what naming the Swift bindings asks for.
    let bridged = ffi.filter(|ffi| ffi.swift_ffi().is_some());
    emit_core(w, m, nested_renders, app, config, bridged)
}

/// SPIKE: nested effects. The Swift pattern for a path to a nested render
/// variant: `["Account", "Render"]` gives `.account(.render)`.
///
/// The path holds Rust identifiers, not the registry names of the variants,
/// so the spike does not support a renamed variant on the path.
fn nested_render_pattern(path: &[&str]) -> String {
    path.iter().rev().fold(String::new(), |inner, name| {
        if inner.is_empty() {
            format!(".{}", case_name(name))
        } else {
            format!(".{}({inner})", case_name(name))
        }
    })
}

/// The SPM package name a `.product(..)` has to name: SPM takes it from the
/// last component of the path, not from anything inside the manifest.
pub(super) fn package_name(package_path: &str) -> &str {
    package_path
        .trim_end_matches('/')
        .rsplit('/')
        .next()
        .unwrap_or(package_path)
}

/// `FfiBridge`, the `CoreBridge` over `BoltFFI`'s class, for its own file beside
/// the generated module.
pub(super) fn ffi_bridge(
    swift: &SwiftFfi,
    class: &str,
    config: &CodeGeneratorConfig,
) -> io::Result<String> {
    render(config, |w| {
        write_doc(
            w,
            &[
                &format!("The generated `CoreBridge`, implemented over BoltFFI's `{class}`: bytes"),
                "in, bytes out, nothing else. It is the only generated type that knows",
                "the Rust core exists — pass a fake to `Core(bridge:handler:)` instead",
                "for previews and tests.",
                "",
                &format!("`@unchecked Sendable` because `{class}` is a class Swift cannot prove"),
                "`Sendable`; its state is a handle into a mutex-guarded bridge on the",
                "Rust side, so calling it from any task is safe.",
            ],
        )?;
        write!(
            w,
            "public struct FfiBridge: CoreBridge, @unchecked Sendable "
        )?;
        indent::block(w, |w| {
            // Qualified by module, so a registered type called `CoreFfi` cannot
            // shadow the one the bindings declare.
            writeln!(w, "private let ffi = {}.{class}()", swift.module)?;
            writeln!(w)?;
            writeln!(w, "public init() {{}}")?;
            writeln!(w)?;
            write!(w, "public func update(_ event: [UInt8]) -> [UInt8] ")?;
            indent::block(w, |w| writeln!(w, "[UInt8](ffi.update(data: Data(event)))"))?;
            writeln!(w)?;
            write!(
                w,
                "public func resolve(_ id: UInt32, _ output: [UInt8]) -> [UInt8] "
            )?;
            indent::block(w, |w| {
                writeln!(w, "[UInt8](ffi.resolve(id: id, data: Data(output)))")
            })?;
            writeln!(w)?;
            write!(w, "public func view() -> [UInt8] ")?;
            indent::block(w, |w| writeln!(w, "[UInt8](ffi.view())"))
        })
    })
}

fn emit_bridge(w: &mut dyn IndentWrite) -> io::Result<()> {
    writeln!(w)?;
    write_doc(
        w,
        &[
            "The core's FFI surface, as bytes. Implement it around the `CoreFfi` your",
            "Rust crate exports, or with a fake for previews and tests.",
        ],
    )?;
    write!(w, "public protocol CoreBridge: Sendable ")?;
    indent::block(w, |w| {
        writeln!(w, "func update(_ event: [UInt8]) -> [UInt8]")?;
        writeln!(
            w,
            "func resolve(_ id: UInt32, _ output: [UInt8]) -> [UInt8]"
        )?;
        writeln!(w, "func view() -> [UInt8]")
    })
}

fn emit_core(
    w: &mut dyn IndentWrite,
    m: &Matched<'_>,
    nested_renders: &[Vec<&str>],
    app: &AppMeta,
    config: &CodeGeneratorConfig,
    ffi: Option<&BoltFfi>,
) -> io::Result<()> {
    let render = m.render_variant();
    // The patterns that `Core` handles as a render: the render variant of the
    // root effect, then (SPIKE: nested effects) the nested render variants.
    let render_patterns = render
        .map(|render| format!(".{}", case_name(render.name)))
        .into_iter()
        .chain(
            nested_renders
                .iter()
                .map(|path| nested_render_pattern(path)),
        )
        .collect::<Vec<_>>();
    let event = render_type(&Format::TypeName(app.event.clone()), config);
    let view_model = render_type(&Format::TypeName(app.view_model.clone()), config);
    let handler = qualify_for_namespace::<Swift>("EffectHandler", m.namespace, config, render_type);
    let dispatcher =
        qualify_for_namespace::<Swift>("EffectDispatcher", m.namespace, config, render_type);

    writeln!(w)?;
    write_core_doc(
        w,
        render.map(|render| render.name),
        !nested_renders.is_empty(),
    )?;
    writeln!(w, "{AVAILABILITY}")?;
    writeln!(w, "@Observable")?;
    writeln!(w, "@MainActor")?;
    write!(w, "public final class Core ")?;
    indent::block(w, |w| {
        let last = render.map_or_else(
            || "The view model as of the last render.".to_string(),
            |render| format!("The view model as of the last `{}`.", render.name),
        );
        write_doc(w, &[&last])?;
        writeln!(w, "public private(set) var view: {view_model}")?;
        writeln!(w, "@ObservationIgnored private let bridge: any CoreBridge")?;
        // The resolve callback captures `self`, which Swift will not allow until
        // every stored property is initialized — hence the implicitly unwrapped
        // optional.
        writeln!(
            w,
            "@ObservationIgnored private var dispatcher: {dispatcher}!"
        )?;
        writeln!(w)?;
        write!(
            w,
            "public init(bridge: any CoreBridge, handler: any {handler}) "
        )?;
        indent::block(w, |w| {
            writeln!(w, "self.bridge = bridge")?;
            writeln!(
                w,
                "self.view = try! {view_model}.bincodeDeserialize(input: bridge.view())"
            )?;
            write!(w, "self.dispatcher = {dispatcher}(handler: handler) ")?;
            indent::lambda(w, "[weak self] id, bytes in", |w| {
                write!(w, "Task ")?;
                indent::lambda(w, "@MainActor in", |w| {
                    writeln!(w, "guard let self else {{ return }}")?;
                    writeln!(w, "self.process(bytes: self.bridge.resolve(id, bytes))")
                })?;
                writeln!(w)
            })?;
            writeln!(w)
        })?;

        if let Some(ffi) = ffi {
            writeln!(w)?;
            write_doc(
                w,
                &[
                    &format!(
                        "Build a `Core` over the `{}` the Rust crate exports — the shell",
                        ffi.class_name()
                    ),
                    "writes the handler and never sees the bridge.",
                ],
            )?;
            write!(w, "public convenience init(handler: any {handler}) ")?;
            indent::block(w, |w| {
                writeln!(w, "self.init(bridge: FfiBridge(), handler: handler)")
            })?;
        }

        emit_methods(w, &event, &view_model, &render_patterns)
    })
}

/// The doc comment of `Core`. `render` is the name of the root render variant,
/// if the root effect has one.
fn write_core_doc(
    w: &mut dyn IndentWrite,
    render: Option<&str>,
    nested_renders: bool,
) -> io::Result<()> {
    let handled = render.map(|render| {
        format!("`{render}` is handled here, so an `EffectHandler` need not implement it.")
    });
    let mut doc = vec![
        "The shell's side of the core: it serializes events, dispatches the",
        "requests that come back, and resolves them through the bridge.",
        "",
    ];
    if let Some(handled) = &handled {
        doc.push(handled);
    }
    // SPIKE: nested effects.
    if nested_renders {
        doc.push(if handled.is_some() {
            "The render of each nested effect is handled here too."
        } else {
            "The render of each nested effect is handled here."
        });
    }
    doc.extend([
        "",
        "`view` is observable, so a SwiftUI view that reads it is invalidated",
        "whenever the core renders.",
    ]);
    write_doc(w, &doc)
}

fn emit_methods(
    w: &mut dyn IndentWrite,
    event: &str,
    view_model: &str,
    render_patterns: &[String],
) -> io::Result<()> {
    writeln!(w)?;
    write_doc(
        w,
        &["Send an event to the core and run the loop it starts."],
    )?;
    write!(w, "public func update(_ event: {event}) ")?;
    indent::block(w, |w| {
        writeln!(
            w,
            "process(bytes: bridge.update(try! event.bincodeSerialize()))"
        )
    })?;
    writeln!(w)?;
    write_doc(
        w,
        &["Serialized requests, as returned by the bridge or pushed by middleware."],
    )?;
    write!(w, "public func process(bytes: [UInt8]) ")?;
    indent::block(w, |w| {
        writeln!(w, "if bytes.isEmpty {{ return }}")?;
        writeln!(
            w,
            "process(try! Requests.bincodeDeserialize(input: bytes).value)"
        )
    })?;
    writeln!(w)?;
    write!(w, "public func process(_ requests: [Request]) ")?;
    indent::block(w, |w| {
        write!(w, "for request in requests ")?;
        indent::block(w, |w| {
            if let [pattern] = render_patterns {
                write!(w, "if case {pattern} = request.effect ")?;
                indent::block(w, |w| emit_update_view(w, view_model))?;
            } else {
                // SPIKE: nested effects. `if case` takes one pattern, so several
                // render patterns need a `switch`. `continue` goes to the next
                // request, as it does in the `if case`.
                write!(w, "switch request.effect ")?;
                indent::switch(w, |w| {
                    indent::case(w, render_patterns.join(", "), |w| {
                        emit_update_view(w, view_model)
                    })?;
                    indent::default_case(w, |w| writeln!(w, "break"))
                })?;
            }
            writeln!(w, "dispatcher.dispatch(request)")
        })
    })
}

/// The body of a render arm of `Core.process`: re-read the view and go to the
/// next request.
fn emit_update_view(w: &mut dyn IndentWrite, view_model: &str) -> io::Result<()> {
    writeln!(
        w,
        "view = try! {view_model}.bincodeDeserialize(input: bridge.view())"
    )?;
    writeln!(w, "continue")
}
