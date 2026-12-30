//! Swift: the `CoreBridge` protocol and the `Core` class.

use std::io;

use facet_generate::{
    generation::{
        CodeGeneratorConfig,
        code::{Code, code},
        indent::IndentWrite,
        swift::{Swift, code, render_type},
    },
    reflection::format::Format,
};

use super::{
    super::{Matched, SWIFT_OBSERVABLE_AVAILABILITY as AVAILABILITY, qualify_for_namespace},
    AppMeta, BoltFfi,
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
    let bridge = bridge();
    // The convenience initializer is only correct when `FfiBridge` is written
    // beside the module, which is what naming the Swift bindings asks for.
    let bridged = ffi.filter(|ffi| ffi.swift_ffi().is_some());
    let core = core(m, app, config, bridged);

    code! {

        $bridge

        $core
    }
    .write(w)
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
pub(super) fn ffi_bridge(swift: &SwiftFfi, class: &str) -> Code {
    let class = Code::raw(class);
    // Qualified by module, so a registered type called `CoreFfi` cannot
    // shadow the one the bindings declare.
    let module = Code::raw(&swift.module);

    code! {
        /// The generated `CoreBridge`, implemented over BoltFFI's `«class»`: bytes
        /// in, bytes out, nothing else. It is the only generated type that knows
        /// the Rust core exists — pass a fake to `Core(bridge:handler:)` instead
        /// for previews and tests.
        ///
        /// `@unchecked Sendable` because `«class»` is a class Swift cannot prove
        /// `Sendable`; its state is a handle into a mutex-guarded bridge on the
        /// Rust side, so calling it from any task is safe.
        public struct FfiBridge: CoreBridge, @unchecked Sendable {
            private let ffi = $module.$class()

            public init() {}

            public func update(_ event: [UInt8]) -> [UInt8] {
                [UInt8](ffi.update(data: Data(event)))
            }

            public func resolve(_ id: UInt32, _ output: [UInt8]) -> [UInt8] {
                [UInt8](ffi.resolve(id: id, data: Data(output)))
            }

            public func view() -> [UInt8] {
                [UInt8](ffi.view())
            }
        }
    }
}

fn bridge() -> Code {
    code! {
        /// The core's FFI surface, as bytes. Implement it around the `CoreFfi` your
        /// Rust crate exports, or with a fake for previews and tests.
        public protocol CoreBridge: Sendable {
            func update(_ event: [UInt8]) -> [UInt8]
            func resolve(_ id: UInt32, _ output: [UInt8]) -> [UInt8]
            func view() -> [UInt8]
        }
    }
}

/// The convenience initializer that builds the generated `FfiBridge`.
fn ffi_initializer(class: &str, handler: &Code) -> Code {
    let class = Code::raw(class);

    code! {
        /// Build a `Core` over the `«class»` the Rust crate exports — the shell
        /// writes the handler and never sees the bridge.
        public convenience init(handler: any $handler) {
            self.init(bridge: FfiBridge(), handler: handler)
        }
    }
}

fn core(
    m: &Matched<'_>,
    app: &AppMeta,
    config: &CodeGeneratorConfig,
    ffi: Option<&BoltFfi>,
) -> Code {
    let availability = Code::raw(AVAILABILITY);
    let render_variant = m
        .render_variant()
        .expect("the plugin only matches an effect with a render variant");
    let render = Code::raw(render_variant.name);
    let render_case = code::case_name(render_variant.name);
    let event = code::render_type(&Format::TypeName(app.event.clone()), config);
    let view_model = code::render_type(&Format::TypeName(app.view_model.clone()), config);
    let handler_api = |name| {
        Code::raw(qualify_for_namespace::<Swift>(
            name,
            m.namespace,
            config,
            render_type,
        ))
    };
    let handler = handler_api("EffectHandler");
    let dispatcher = handler_api("EffectDispatcher");
    let ffi_initializer = ffi.map(|ffi| ffi_initializer(ffi.class_name(), &handler));

    // The resolve callback captures `self`, which Swift will not allow until
    // every stored property is initialized — hence the implicitly unwrapped
    // optional for `dispatcher`.
    code! {
        /// The shell's side of the core: it serializes events, dispatches the
        /// requests that come back, and resolves them through the bridge.
        ///
        /// `«render»` is handled here, so an `EffectHandler` need not implement it.
        ///
        /// `view` is observable, so a SwiftUI view that reads it is invalidated
        /// whenever the core renders.
        $availability
        @Observable
        @MainActor
        public final class Core {
            /// The view model as of the last `«render»`.
            public private(set) var view: $view_model
            @ObservationIgnored private let bridge: any CoreBridge
            @ObservationIgnored private var dispatcher: $dispatcher!

            public init(bridge: any CoreBridge, handler: any $handler) {
                self.bridge = bridge
                self.view = try! $view_model.bincodeDeserialize(input: bridge.view())
                self.dispatcher = $dispatcher(handler: handler) { [weak self] id, bytes in
                    Task { @MainActor in
                        guard let self else { return }
                        self.process(bytes: self.bridge.resolve(id, bytes))
                    }
                }
            }

            $ffi_initializer

            /// Send an event to the core and run the loop it starts.
            public func update(_ event: $event) {
                process(bytes: bridge.update(try! event.bincodeSerialize()))
            }

            /// Serialized requests, as returned by the bridge or pushed by the effect router.
            public func process(bytes: [UInt8]) {
                if bytes.isEmpty { return }
                process(try! Requests.bincodeDeserialize(input: bytes).value)
            }

            public func process(_ requests: [Request]) {
                for request in requests {
                    if case .$render_case = request.effect {
                        view = try! $view_model.bincodeDeserialize(input: bridge.view())
                        continue
                    }
                    dispatcher.dispatch(request)
                }
            }
        }
    }
}
