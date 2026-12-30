//! TypeScript: the `CoreBridge` interface and the `Core` class.

use std::io;

use facet_generate::{
    generation::{
        CodeGeneratorConfig,
        bincode::typescript::write_serialize_value,
        code::{Code, code},
        indent::IndentWrite,
        typescript::{TypeScript, code, render_type},
    },
    reflection::format::{Format, QualifiedTypeName},
};
use heck::ToUpperCamelCase;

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
    // TypeScript generates one file per module, so the bridge goes in here
    // rather than into a companion file.
    let bridged = ffi.filter(|ffi| ffi.typescript_ffi().is_some());
    let ffi_bridge = bridged.map(|ffi| ffi_bridge(ffi.class_name()));
    let core = core(m, app, config, bridged)?;

    code! {

        $bridge

        $ffi_bridge

        $core
    }
    .write(w)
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

fn bridge() -> Code {
    code! {
        /**
         * The core's FFI surface, as bytes. Implement it around the bindings your
         * Rust crate exports, or with a fake for tests.
         */
        export interface CoreBridge {
            update(event: Uint8Array): Uint8Array;
            resolve(id: uint32, output: Uint8Array): Uint8Array;
            view(): Uint8Array;
        }
    }
}

fn core(
    m: &Matched<'_>,
    app: &AppMeta,
    config: &CodeGeneratorConfig,
    ffi: Option<&BoltFfi>,
) -> io::Result<Code> {
    let render_variant = m
        .render_variant()
        .expect("the plugin only matches an effect with a render variant");
    let render = Code::raw(render_variant.name);
    let render_kind = code::string_literal(render_variant.name);
    let event_format = Format::TypeName(app.event.clone());
    let event = code::render_type(&event_format, config);
    let serialize_event =
        Code::from_writer(|w| write_serialize_value(w, "event", &event_format, config))?;
    let view_model = code::render_type(&Format::TypeName(app.view_model.clone()), config);
    let deserialize_view = deserialize_expr(&app.view_model, config);
    let handler_api = |name| {
        Code::raw(qualify_for_namespace::<TypeScript>(
            name,
            m.namespace,
            config,
            render_type,
        ))
    };
    let handler = handler_api("EffectHandler");
    let dispatcher = handler_api("EffectDispatcher");
    let create = ffi.map(|ffi| create(ffi.class_name(), &handler, &view_model));

    Ok(code! {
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
    })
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
         * Build a `Core` over the `«class»` the Rust crate exports, once the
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
