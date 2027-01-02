//! Kotlin: the `CoreBridge` interface and the `Core` class.

use facet_generate::{
    generation::{
        CodeGeneratorConfig,
        code::{Code, code},
        kotlin::{Kotlin, code},
        plugin::Item,
    },
    reflection::format::Format,
};

use super::{super::qualify_for_namespace, AppMeta, BoltFfi, CoreEffect, CorePlugin};

/// `CoreBridge`, `Core` and, if the Kotlin bindings are configured,
/// `FfiBridge`, in a file of its own.
pub(super) fn items(plugin: &CorePlugin, config: &CodeGeneratorConfig) -> Vec<Item> {
    let app = plugin.app.qualified_for::<Kotlin>(config);
    // `Core` has the secondary constructor only if there is an `FfiBridge`.
    let ffi = plugin.ffi_for(BoltFfi::kotlin_ffi);
    let class = ffi.map(|(class, _)| class);

    let mut items = vec![
        Item::interface("CoreBridge", CORE_BRIDGE),
        Item::class("Core", core(&plugin.effect, &app, config, class)),
    ];
    if let Some((class, kotlin)) = ffi {
        // The class resolves without an import when BoltFFI generated it into
        // the package the types are generated into.
        let imports = kotlin
            .package
            .iter()
            .filter(|package| *package != config.module_name())
            .map(|package| format!("import {package}.{class}"));
        items.push(Item::class("FfiBridge", ffi_bridge(class)).in_own_file(imports));
    }
    items
}

/// Returns `name`, a type of the handler API, in the form used by the `Core`.
fn handler_api(effect: &CoreEffect, config: &CodeGeneratorConfig, name: &str) -> Code {
    qualify_for_namespace::<Kotlin>(name, &effect.name.namespace, config, code::render_type)
}

/// `FfiBridge`, the `CoreBridge` over `BoltFFI`'s class, for its own file in the
/// generated package.
fn ffi_bridge(class: &str) -> Code {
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

const CORE_BRIDGE: Code = code! {
    /**
     * The core's FFI surface, as bytes. Implement it around the `CoreFfi` your
     * Rust crate exports, or with a fake for tests.
     */
    interface CoreBridge {
        fun update(event: ByteArray): ByteArray
        fun resolve(id: UInt, output: ByteArray): ByteArray
        fun view(): ByteArray
    }
};

/// The secondary constructor that builds the generated `FfiBridge`, so a shell
/// that uses the `BoltFFI` bindings never names a bridge at all.
fn ffi_constructor(class: &str, handler: &Code) -> Code {
    let class = Code::raw(class);

    code! {
        /**
         * Build a `Core` over the `«class»` exported by the Rust crate — the shell
         * writes the handler and never sees the bridge.
         */
        constructor(handler: $handler, scope: CoroutineScope) : this(FfiBridge(), handler, scope)
    }
}

fn core(
    effect: &CoreEffect,
    app: &AppMeta,
    config: &CodeGeneratorConfig,
    ffi_class: Option<&str>,
) -> Code {
    let render = Code::raw(&effect.render_variant);
    let render_class = code::variant_class_name(&effect.name.name, &effect.render_variant);
    let effect_type = handler_api(effect, config, &effect.name.name);
    let handler = handler_api(effect, config, "EffectHandler");
    let dispatcher = handler_api(effect, config, "EffectDispatcher");
    let event = code::render_type(&Format::TypeName(app.event.clone()), config);
    let view_model = code::render_type(&Format::TypeName(app.view_model.clone()), config);
    let ffi_constructor = ffi_class.map(|class| ffi_constructor(class, &handler));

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
                    if (request.effect is $effect_type.$render_class) {
                        _view.value = $view_model.bincodeDeserialize(bridge.view())
                        continue
                    }
                    scope.launch { dispatcher.dispatch(request) }
                }
            }
        }
    }
}
