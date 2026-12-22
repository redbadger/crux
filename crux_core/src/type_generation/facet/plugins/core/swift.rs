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
pub(super) fn emit(
    w: &mut dyn IndentWrite,
    m: &Matched<'_>,
    app: &AppMeta,
    config: &CodeGeneratorConfig,
    ffi: Option<&BoltFfi>,
) -> io::Result<()> {
    emit_bridge(w)?;
    // The convenience initializer is only correct when `FfiBridge` is written
    // beside the module, which is what naming the Swift bindings asks for.
    let bridged = ffi.filter(|ffi| ffi.swift_ffi().is_some());
    emit_core(w, m, app, config, bridged)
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
    app: &AppMeta,
    config: &CodeGeneratorConfig,
    ffi: Option<&BoltFfi>,
) -> io::Result<()> {
    let render = m
        .render_variant()
        .expect("the plugin only matches an effect with a render variant");
    let render_case = case_name(render.name);
    let event = render_type(&Format::TypeName(app.event.clone()), config);
    let view_model = render_type(&Format::TypeName(app.view_model.clone()), config);
    let handler = qualify_for_namespace::<Swift>("EffectHandler", m.namespace, config, render_type);
    let dispatcher =
        qualify_for_namespace::<Swift>("EffectDispatcher", m.namespace, config, render_type);

    writeln!(w)?;
    write_doc(
        w,
        &[
            "The shell's side of the core: it serializes events, dispatches the",
            "requests that come back, and resolves them through the bridge.",
            "",
            &format!(
                "`{}` is handled here, so an `EffectHandler` need not implement it.",
                render.name
            ),
            "",
            "`view` is observable, so a SwiftUI view that reads it is invalidated",
            "whenever the core renders.",
        ],
    )?;
    writeln!(w, "{AVAILABILITY}")?;
    writeln!(w, "@Observable")?;
    writeln!(w, "@MainActor")?;
    write!(w, "public final class Core ")?;
    indent::block(w, |w| {
        write_doc(
            w,
            &[&format!("The view model as of the last `{}`.", render.name)],
        )?;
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

        emit_methods(w, &event, &view_model, &render_case)
    })
}

fn emit_methods(
    w: &mut dyn IndentWrite,
    event: &str,
    view_model: &str,
    render_case: &str,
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
        &["Serialized requests, as returned by the bridge or pushed by the effect router."],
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
            write!(w, "if case .{render_case} = request.effect ")?;
            indent::block(w, |w| {
                writeln!(
                    w,
                    "view = try! {view_model}.bincodeDeserialize(input: bridge.view())"
                )?;
                writeln!(w, "continue")
            })?;
            writeln!(w, "dispatcher.dispatch(request)")
        })
    })
}
