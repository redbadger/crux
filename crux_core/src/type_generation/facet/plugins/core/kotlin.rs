//! Kotlin: the `CoreBridge` interface and the `Core` class.

use std::io;

use facet_generate::{
    generation::{
        CodeGeneratorConfig,
        code::{Code, code},
        indent::IndentWrite,
        kotlin::{Kotlin, code, render_type},
    },
    reflection::format::Format,
};

use super::{
    super::{Matched, qualify_for_namespace},
    AppMeta, BoltFfi,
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
    let bridge = bridge();
    // The secondary constructor is only correct when `FfiBridge` is written
    // beside the module, which is what naming the Kotlin bindings asks for.
    let bridged = ffi.filter(|ffi| ffi.kotlin_ffi().is_some());
    let core = core(m, app, config, bridged);

    code! {

        $bridge

        $core
    }
    .write(w)
}

/// Returns `name`, a type of the handler API, in the form used by the `Core`.
fn handler_api(m: &Matched<'_>, config: &CodeGeneratorConfig, name: &str) -> Code {
    Code::raw(qualify_for_namespace::<Kotlin>(
        name,
        m.namespace,
        config,
        render_type,
    ))
}

/// `FfiBridge`, the `CoreBridge` over `BoltFFI`'s class, for its own file in the
/// generated package.
pub(super) fn ffi_bridge(class: &str) -> Code {
    let class = Code::raw(class);

    code! {
        /**
         * The generated `CoreBridge`, implemented over BoltFFI's `«class»`: bytes
         * in, bytes out, nothing else. It is the only generated type that knows
         * the Rust core exists — pass a fake to `Core(bridge, handler, scope)`
         * instead for tests.
         *
         * `«class»` holds a handle to the Rust side, so closing an `FfiBridge`
         * releases the core it wraps.
         */
        class FfiBridge(private val ffi: $class = $class()) : CoreBridge, AutoCloseable {
            override fun update(event: ByteArray): ByteArray = ffi.update(event)

            override fun resolve(id: UInt, output: ByteArray): ByteArray = ffi.resolve(id, output)

            override fun view(): ByteArray = ffi.view()

            override fun close() = ffi.close()
        }
    }
}

fn bridge() -> Code {
    code! {
        /**
         * The core's FFI surface, as bytes. Implement it around the `CoreFfi` your
         * Rust crate exports, or with a fake for tests.
         */
        interface CoreBridge {
            fun update(event: ByteArray): ByteArray
            fun resolve(id: UInt, output: ByteArray): ByteArray
            fun view(): ByteArray
        }
    }
}

/// The secondary constructor that builds the generated `FfiBridge`, so a shell
/// that uses the `BoltFFI` bindings never names a bridge at all.
fn ffi_constructor(class: &str, handler: &Code) -> Code {
    let class = Code::raw(class);

    code! {
        /**
         * Build a `Core` over the `«class»` the Rust crate exports — the shell
         * writes the handler and never sees the bridge.
         */
        constructor(handler: $handler, scope: CoroutineScope) : this(FfiBridge(), handler, scope)
    }
}

fn core(
    m: &Matched<'_>,
    app: &AppMeta,
    config: &CodeGeneratorConfig,
    ffi: Option<&BoltFfi>,
) -> Code {
    let render_variant = m
        .render_variant()
        .expect("the plugin only matches an effect with a render variant");
    let render = Code::raw(render_variant.name);
    let render_class = code::nested_variant_class_name(m.name, render_variant.name);
    let effect = handler_api(m, config, m.name);
    let handler = handler_api(m, config, "EffectHandler");
    let dispatcher = handler_api(m, config, "EffectDispatcher");
    let event = code::render_type(&Format::TypeName(app.event.clone()), config);
    let view_model = code::render_type(&Format::TypeName(app.view_model.clone()), config);
    let ffi_constructor = ffi.map(|ffi| ffi_constructor(ffi.class_name(), &handler));

    code! {
        /**
         * The shell's side of the core: it serializes events, dispatches the
         * requests that come back, and resolves them through the bridge.
         *
         * `«render»` is handled here, so an `EffectHandler` need not implement it.
         * Each request is dispatched in its own coroutine on `scope`.
         */
        class Core(
            private val bridge: CoreBridge,
            handler: $handler,
            private val scope: CoroutineScope,
        ) {
            private val _view = MutableStateFlow($view_model.bincodeDeserialize(bridge.view()))
            /** The view model as of the last `«render»`. */
            val view: StateFlow<$view_model> = _view.asStateFlow()
            private val dispatcher = $dispatcher(handler) { id, bytes ->
                scope.launch { process(bridge.resolve(id, bytes)) }
            }

            $ffi_constructor

            /** Send an event to the core and run the loop it starts. */
            fun update(event: $event) {
                process(bridge.update(event.bincodeSerialize()))
            }

            /** Serialized requests, as returned by the bridge or pushed by the effect router. */
            fun process(bytes: ByteArray) {
                if (bytes.isEmpty()) return
                process(Requests.bincodeDeserialize(bytes).value)
            }

            fun process(requests: List<Request>) {
                for (request in requests) {
                    if (request.effect is $effect.$render_class) {
                        _view.value = $view_model.bincodeDeserialize(bridge.view())
                        continue
                    }
                    scope.launch { dispatcher.dispatch(request) }
                }
            }
        }
    }
}
