//! Kotlin: the `CoreBridge` interface and the `Core` class.

use std::io;

use facet_generate::{
    generation::{
        CodeGeneratorConfig,
        indent::{self, IndentWrite},
        kotlin::{Kotlin, nested_variant_class_name, render_type, write_doc},
    },
    reflection::format::Format,
};

use super::{
    super::{Matched, qualify_for_namespace},
    AppMeta, BoltFfi, render,
};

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
    // The secondary constructor is only correct when `FfiBridge` is written
    // beside the module, which is what naming the Kotlin bindings asks for.
    let bridged = ffi.filter(|ffi| ffi.kotlin_ffi().is_some());
    emit_core(w, m, app, config, bridged)
}

/// Returns `name`, a type of the handler API, in the form used by the `Core`.
fn handler_api(m: &Matched<'_>, config: &CodeGeneratorConfig, name: &str) -> String {
    qualify_for_namespace::<Kotlin>(name, m.namespace, config, render_type)
}

/// `FfiBridge`, the `CoreBridge` over `BoltFFI`'s class, for its own file in the
/// generated package.
pub(super) fn ffi_bridge(class: &str, config: &CodeGeneratorConfig) -> io::Result<String> {
    render(config, |w| {
        write_doc(
            w,
            &[
                &format!("The generated `CoreBridge`, implemented over BoltFFI's `{class}`: bytes"),
                "in, bytes out, nothing else. It is the only generated type that knows",
                "the Rust core exists — pass a fake to `Core(bridge, handler, scope)`",
                "instead for tests.",
                "",
                &format!("`{class}` holds a handle to the Rust side, so closing an `FfiBridge`"),
                "releases the core it wraps.",
            ],
        )?;
        write!(
            w,
            "class FfiBridge(private val ffi: {class} = {class}()) : CoreBridge, AutoCloseable "
        )?;
        indent::block(w, |w| {
            writeln!(
                w,
                "override fun update(event: ByteArray): ByteArray = ffi.update(event)"
            )?;
            writeln!(w)?;
            writeln!(
                w,
                "override fun resolve(id: UInt, output: ByteArray): ByteArray = ffi.resolve(id, output)"
            )?;
            writeln!(w)?;
            writeln!(w, "override fun view(): ByteArray = ffi.view()")?;
            writeln!(w)?;
            writeln!(w, "override fun close() = ffi.close()")
        })
    })
}

fn emit_bridge(w: &mut dyn IndentWrite) -> io::Result<()> {
    writeln!(w)?;
    write_doc(
        w,
        &[
            "The core's FFI surface, as bytes. Implement it around the `CoreFfi` your",
            "Rust crate exports, or with a fake for tests.",
        ],
    )?;
    write!(w, "interface CoreBridge ")?;
    indent::block(w, |w| {
        writeln!(w, "fun update(event: ByteArray): ByteArray")?;
        writeln!(w, "fun resolve(id: UInt, output: ByteArray): ByteArray")?;
        writeln!(w, "fun view(): ByteArray")
    })
}

/// The secondary constructor that builds the generated `FfiBridge`, so a shell
/// that uses the `BoltFFI` bindings never names a bridge at all.
fn emit_ffi_constructor(w: &mut dyn IndentWrite, class: &str, handler: &str) -> io::Result<()> {
    writeln!(w)?;
    write_doc(
        w,
        &[
            &format!("Build a `Core` over the `{class}` the Rust crate exports — the shell"),
            "writes the handler and never sees the bridge.",
        ],
    )?;
    writeln!(
        w,
        "constructor(handler: {handler}, scope: CoroutineScope) : this(FfiBridge(), handler, scope)"
    )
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
    let render_class = nested_variant_class_name(m.name, render.name);
    let effect = handler_api(m, config, m.name);
    let handler = handler_api(m, config, "EffectHandler");
    let dispatcher = handler_api(m, config, "EffectDispatcher");
    let event = render_type(&Format::TypeName(app.event.clone()), config);
    let view_model = render_type(&Format::TypeName(app.view_model.clone()), config);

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
            "Each request is dispatched in its own coroutine on `scope`.",
        ],
    )?;
    writeln!(w, "class Core(")?;
    indent::indent(w, |w| {
        writeln!(w, "private val bridge: CoreBridge,")?;
        writeln!(w, "handler: {handler},")?;
        writeln!(w, "private val scope: CoroutineScope,")
    })?;
    write!(w, ") ")?;
    indent::block(w, |w| {
        writeln!(
            w,
            "private val _view = MutableStateFlow({view_model}.bincodeDeserialize(bridge.view()))"
        )?;
        write_doc(
            w,
            &[&format!("The view model as of the last `{}`.", render.name)],
        )?;
        writeln!(w, "val view: StateFlow<{view_model}> = _view.asStateFlow()")?;
        write!(w, "private val dispatcher = {dispatcher}(handler) ")?;
        indent::lambda(w, "id, bytes ->", |w| {
            writeln!(w, "scope.launch {{ process(bridge.resolve(id, bytes)) }}")
        })?;
        writeln!(w)?;

        if let Some(ffi) = ffi {
            emit_ffi_constructor(w, ffi.class_name(), &handler)?;
        }

        writeln!(w)?;
        write_doc(
            w,
            &["Send an event to the core and run the loop it starts."],
        )?;
        write!(w, "fun update(event: {event}) ")?;
        indent::block(w, |w| {
            writeln!(w, "process(bridge.update(event.bincodeSerialize()))")
        })?;
        writeln!(w)?;
        write_doc(
            w,
            &["Serialized requests, as returned by the bridge or pushed by the effect router."],
        )?;
        write!(w, "fun process(bytes: ByteArray) ")?;
        indent::block(w, |w| {
            writeln!(w, "if (bytes.isEmpty()) return")?;
            writeln!(w, "process(Requests.bincodeDeserialize(bytes).value)")
        })?;
        writeln!(w)?;
        write!(w, "fun process(requests: List<Request>) ")?;
        indent::block(w, |w| {
            write!(w, "for (request in requests) ")?;
            indent::block(w, |w| {
                write!(w, "if (request.effect is {effect}.{render_class}) ")?;
                indent::block(w, |w| {
                    writeln!(
                        w,
                        "_view.value = {view_model}.bincodeDeserialize(bridge.view())"
                    )?;
                    writeln!(w, "continue")
                })?;
                writeln!(w, "scope.launch {{ dispatcher.dispatch(request) }}")
            })
        })
    })
}
