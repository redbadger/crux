//! TypeScript: the `CoreBridge` interface and the `Core` class.

use facet_generate::{
    generation::{
        CodeGeneratorConfig,
        bincode::typescript::serialize_value,
        code::{Code, code},
        plugin::Item,
        typescript::{TypeScript, code},
    },
    reflection::format::{Format, QualifiedTypeName},
};
use heck::ToUpperCamelCase;

use super::{super::qualify_for_namespace, AppMeta, BoltFfi, CoreEffect, CorePlugin};

/// `CoreBridge`, `Core` and, if the TypeScript bindings are configured,
/// `FfiBridge`. TypeScript has one file for each module, so `FfiBridge` goes
/// beside `Core`.
pub(super) fn items(plugin: &CorePlugin, config: &CodeGeneratorConfig) -> Vec<Item> {
    let app = plugin.app.qualified_for::<TypeScript>(config);
    let class = plugin
        .ffi_for(BoltFfi::typescript_ffi)
        .map(|(class, _)| class);

    let mut items = vec![Item::interface("CoreBridge", CORE_BRIDGE)];
    items.extend(class.map(|class| Item::class("FfiBridge", ffi_bridge(class))));
    items.push(Item::class(
        "Core",
        core(&plugin.effect, &app, config, class),
    ));
    items
}

/// `FfiBridge`, the `CoreBridge` over `BoltFFI`'s wasm bindings.
fn ffi_bridge(class: &str) -> Code {
    let class = Code::raw(class);

    code! {
        /**
         * The generated `CoreBridge`, implemented over BoltFFI's `«class»`: bytes
         * in, bytes out, nothing else. `«class».new()` reaches into the wasm
         * module, so build one only once the package has loaded — `Core.create`
         * waits for that.
         */
        export class FfiBridge implements CoreBridge {
            private readonly ffi = boltffi.$class.new();

            update(event: Uint8Array): Uint8Array {
                return this.ffi.update(event);
            }

            resolve(id: uint32, output: Uint8Array): Uint8Array {
                return this.ffi.resolve(id, output);
            }

            view(): Uint8Array {
                return this.ffi.view();
            }
        }
    }
}

const CORE_BRIDGE: Code = code! {
    /**
     * The core's FFI surface, as bytes. Implement it around the bindings your
     * Rust crate exports, or with a fake for tests.
     */
    export interface CoreBridge {
        update(event: Uint8Array): Uint8Array;
        resolve(id: uint32, output: Uint8Array): Uint8Array;
        view(): Uint8Array;
    }
};

fn core(
    effect: &CoreEffect,
    app: &AppMeta,
    config: &CodeGeneratorConfig,
    ffi_class: Option<&str>,
) -> Code {
    let render = Code::raw(&effect.render_variant);
    let render_kind = code::string_literal(&effect.render_variant);
    let event_format = Format::TypeName(app.event.clone());
    let event = code::render_type(&event_format, config);
    let serialize_event = serialize_value(&code! { event }, &event_format, config);
    let view_model = code::render_type(&Format::TypeName(app.view_model.clone()), config);
    let deserialize_view = deserialize_expr(&app.view_model, config);
    let handler_api = |name| {
        qualify_for_namespace::<TypeScript>(name, &effect.name.namespace, config, code::render_type)
    };
    let handler = handler_api("EffectHandler");
    let dispatcher = handler_api("EffectDispatcher");
    let create = ffi_class.map(|class| create(class, &handler, &view_model));

    code! {
        /**
         * The shell's side of the core: it serializes events, dispatches the
         * requests that come back, and resolves them through the bridge.
         *
         * `«render»` is handled here, so an `EffectHandler` need not implement it.
         */
        export class Core {
            /** The view model as of the last `«render»`. */
            public view: $view_model;
            private readonly dispatcher: $dispatcher;

            constructor(
                private readonly bridge: CoreBridge,
                handler: $handler,
                private readonly onView: (view: $view_model) => void,
            ) {
                this.view = this.readView();
                this.dispatcher = new $dispatcher(handler, (id, bytes) => {
                    this.processBytes(this.bridge.resolve(id, bytes));
                });
            }

            $create

            /** Send an event to the core and run the loop it starts. */
            public update(event: $event): void {
                const serializer = new BincodeSerializer();
                $serialize_event
                this.processBytes(this.bridge.update(serializer.getBytes()));
            }

            /** Serialized requests, as returned by the bridge or pushed by the effect router. */
            public processBytes(bytes: Uint8Array): void {
                if (bytes.length === 0) { return; }
                const deserializer = new BincodeDeserializer(bytes);
                this.process(Requests.deserialize(deserializer).value);
            }

            public process(requests: Request[]): void {
                for (const request of requests) {
                    if (request.effect.kind === $render_kind) {
                        this.view = this.readView();
                        this.onView(this.view);
                        continue;
                    }
                    this.dispatcher.dispatch(request);
                }
            }

            private readView(): $view_model {
                const deserializer = new BincodeDeserializer(this.bridge.view());
                return $deserialize_view;
            }
        }
    }
}

/// The one-argument constructor, as a static factory: the wasm module has to
/// finish loading before `CoreFfi.new()` can be called, and a constructor
/// cannot await.
fn create(class: &str, handler: &Code, view_model: &Code) -> Code {
    let class = Code::raw(class);

    // `initialized` is not in the package's type declarations, so it has to be
    // reached for explicitly.
    code! {
        /**
         * Build a `Core` over the `«class»` exported by the Rust crate, once the
         * wasm module has loaded.
         */
        public static async create(
            handler: $handler,
            onView: (view: $view_model) => void,
        ): Promise<Core> {
            await (boltffi as unknown as { initialized: Promise<void> }).initialized;
            return new Core(new FfiBridge(), handler, onView);
        }
    }
}

/// How the bincode emitter spells "read one of these from `deserializer`": an
/// enum has a free function, reached through its namespace's import like the
/// type itself, and everything else a static method. `name` is in the
/// emitter's spelling, which is what the enum lookup is keyed by.
fn deserialize_expr(name: &QualifiedTypeName, config: &CodeGeneratorConfig) -> Code {
    if config.is_enum(name) {
        let function = QualifiedTypeName {
            namespace: name.namespace.clone(),
            name: format!("deserialize{}", name.name),
        };
        let function = Code::raw(function.format(ToUpperCamelCase::to_upper_camel_case, "."));
        code! { $function(deserializer) }
    } else {
        let type_name = Code::raw(name.format(ToUpperCamelCase::to_upper_camel_case, "."));
        code! { $type_name.deserialize(deserializer) }
    }
}
