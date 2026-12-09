//! Swift: the `CoreBridge` protocol and the `Core` class.

use std::io;

use facet_generate::{
    generation::{
        CodeGeneratorConfig,
        code::{Code, code},
        indent::IndentWrite,
        swift::{Swift, case_name, code, render_type},
    },
    reflection::format::Format,
};

use super::{
    super::{RootEffect, SWIFT_OBSERVABLE_AVAILABILITY as AVAILABILITY, qualify_for_namespace},
    AppMeta, BoltFfi,
};
use crate::type_generation::facet::SwiftFfi;

/// `app` refers to the event and the view model as `config`'s module does.
///
/// SPIKE: nested effects. `nested_renders` holds the paths of Rust variant
/// identifiers to the render variants of the nested effects, for example
/// `["Account", "Render"]`. `Core` treats each one as a render.
pub(super) fn emit(
    w: &mut dyn IndentWrite,
    effect: &RootEffect,
    nested_renders: &[Vec<&str>],
    app: &AppMeta,
    config: &CodeGeneratorConfig,
    ffi: Option<&BoltFfi>,
) -> io::Result<()> {
    let bridge = bridge();
    // The convenience initializer is only correct when `FfiBridge` is written
    // beside the module, which is what naming the Swift bindings asks for.
    let bridged = ffi.filter(|ffi| ffi.swift_ffi().is_some());
    let core = core(effect, nested_renders, app, config, bridged);

    code! {

        $bridge

        $core
    }
    .write(w)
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
        /// Build a `Core` over the `«class»` exported by the Rust crate — the shell
        /// writes the handler and never sees the bridge.
        public convenience init(handler: any $handler) {
            self.init(bridge: FfiBridge(), handler: handler)
        }
    }
}

/// The doc comment of `Core`. `render` is the name of the root render variant,
/// if the root effect has one.
fn core_doc(render: Option<&str>, nested_renders: bool) -> Code {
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
    code::doc(&doc)
}

/// The statement of `Core.process` that handles a render: it reads the view
/// again, and goes to the next request.
fn handle_render(patterns: &[String], view_model: &Code) -> Code {
    let pattern = Code::raw(patterns.join(", "));
    if patterns.len() == 1 {
        return code! {
            if case $pattern = request.effect {
                view = try! $view_model.bincodeDeserialize(input: bridge.view())
                continue
            }
        };
    }
    // SPIKE: nested effects. `if case` takes one pattern, so several render
    // patterns need a `switch`. `continue` goes to the next request, as it does
    // in the `if case`.
    code! {
        switch request.effect {
        case $pattern:
            view = try! $view_model.bincodeDeserialize(input: bridge.view())
            continue
        default:
            break
        }
    }
}

fn core(
    effect: &RootEffect,
    nested_renders: &[Vec<&str>],
    app: &AppMeta,
    config: &CodeGeneratorConfig,
    ffi: Option<&BoltFfi>,
) -> Code {
    let availability = Code::raw(AVAILABILITY);
    let render = effect.render_variant.as_deref();
    let doc = core_doc(render, !nested_renders.is_empty());
    let view_doc = code::doc(&[render.map_or_else(
        || "The view model as of the last render.".to_string(),
        |render| format!("The view model as of the last `{render}`."),
    )]);
    // The patterns that `Core` handles as a render: the render variant of the
    // root effect, then (SPIKE: nested effects) the nested render variants.
    let render_patterns: Vec<String> = render
        .map(|render| format!(".{}", case_name(render)))
        .into_iter()
        .chain(
            nested_renders
                .iter()
                .map(|path| nested_render_pattern(path)),
        )
        .collect();
    let event = code::render_type(&Format::TypeName(app.event.clone()), config);
    let view_model = code::render_type(&Format::TypeName(app.view_model.clone()), config);
    let handle_render = handle_render(&render_patterns, &view_model);
    let handler_api = |name| {
        Code::raw(qualify_for_namespace::<Swift>(
            name,
            &effect.name.namespace,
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
        $doc
        $availability
        @Observable
        @MainActor
        public final class Core {
            $view_doc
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
                    $handle_render
                    dispatcher.dispatch(request)
                }
            }
        }
    }
}
