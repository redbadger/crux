//! Emits the shell's side of the core loop: a byte-level `CoreBridge` the
//! shell implements around its FFI bindings, and a `Core` that drives the loop
//! through it.
//!
//! The loop is the same in every shell and every language — serialize the
//! event, cross the FFI, deserialize the requests, dispatch each one, resolve
//! with what comes back, and go round again — so it is generated rather than
//! written out once per app.
//!
//! `Core` and `CoreBridge` refer to `Request` and `Requests`, so they go in the
//! module of `Request`, which is ROOT (see [`RootEffect`]). They cannot go
//! beside the app's effect, because that effect can be in a namespace, and the
//! module of a namespace cannot refer to ROOT.
//!
//! `Core` owns the render variant: it intercepts it before dispatching,
//! re-reads the view from the bridge and notifies. That is why it is emitted
//! only for an effect that has one, and why the handler's `render` method has a
//! default that does nothing.
//!
//! SPIKE: nested effects. A render variant of a nested effect crosses the FFI
//! inside the host's variant, for example `.account(.render)`. The Swift
//! `Core` treats it as a render too, and the Swift `Core` is also emitted when
//! only a nested effect has a render variant. Kotlin, TypeScript and C# do not
//! do this yet: their `Core` handles only the render variant of the first
//! effect. `CodeGenerator` rejects a nested effect in these languages.
//!
//! When the shell tells type generation where `BoltFFI` put its bindings (see
//! [`BoltFfi`]), the adapter between the two is generated as well: an
//! `FfiBridge` implementing `CoreBridge` over `CoreFfi`, and a one-argument
//! `Core` constructor that builds one. `CoreBridge` stays, because it is the
//! seam a fake or a middleware stack plugs into.

mod csharp;
mod kotlin;
mod swift;
mod typescript;

use std::{io, sync::Arc};

use facet_generate::{
    generation::{
        CodeGeneratorConfig,
        csharp::CSharp,
        indent::{IndentWrite, IndentedWriter},
        kotlin::Kotlin,
        plugin::{CompanionFile, EmitContext, EmitterPlugin},
        swift::Swift,
        typescript::TypeScript,
    },
    reflection::format::Format,
};

use super::{Matched, Requalify, RootEffect, bincode_import_path, serializes_output};
use crate::type_generation::facet::{AppMeta, BoltFfi, EffectMeta};

/// The stem of the companion file the bridge is written into, beside the
/// module: `FfiBridge.swift`, `FfiBridge.kt` and `FfiBridge.cs`.
pub const FFI_BRIDGE_FILE: &str = "FfiBridge";

/// Emits `CoreBridge` and `Core`, and — when the FFI bindings are named —
/// `FfiBridge`.
#[derive(Debug, Clone)]
pub struct CorePlugin {
    effects: Arc<[EffectMeta]>,
    root_effect: RootEffect,
    app: AppMeta,
    ffi: Option<BoltFfi>,
}

impl CorePlugin {
    pub fn new(
        effects: &Arc<[EffectMeta]>,
        root_effect: RootEffect,
        app: AppMeta,
        ffi: Option<BoltFfi>,
    ) -> Self {
        Self {
            effects: Arc::clone(effects),
            root_effect,
            app,
            ffi,
        }
    }

    /// The app's event and view model in `Language`'s spelling. [`AppMeta`] records
    /// them as the registry names them, so this is the one place they are
    /// respelled.
    fn app<Language: Requalify>(&self, config: &CodeGeneratorConfig) -> AppMeta {
        AppMeta {
            event: Language::requalify(config, &self.app.event),
            view_model: Language::requalify(config, &self.app.view_model),
        }
    }

    /// SPIKE: nested effects. The paths from the first registered effect to
    /// the render variants of its nested effects, at any depth (see
    /// [`EffectMeta::render_paths`]). The render variant of the first effect
    /// itself is not in the list, because [`Matched::render_variant`] gives it.
    fn nested_render_paths(&self) -> Vec<Vec<&str>> {
        self.effects
            .first()
            .map(|effect| {
                effect
                    .render_paths(&self.effects)
                    .into_iter()
                    .filter(|path| path.len() > 1)
                    .collect()
            })
            .unwrap_or_default()
    }

    /// `Core` uses fixed names and owns the view loop, so it is emitted for the
    /// first registered effect, and only if that effect has a render variant.
    ///
    /// SPIKE: nested effects. With `nested`, a render variant of a nested
    /// effect, at any depth, also counts. Only Swift passes `true`. The other
    /// languages do not handle a nested render in `Core` yet, so for them a
    /// host with no render variant of its own gets no `Core`.
    /// `CodeGenerator::check_boltffi` uses the same rule for each language.
    ///
    /// The hooks that are called once for each module use this check, because
    /// they get no container to match against.
    fn emits_core(&self, nested: bool) -> bool {
        self.effects
            .first()
            .is_some_and(|effect| effect.variants.iter().any(|variant| variant.render))
            || (nested && !self.nested_render_paths().is_empty())
    }

    /// Calls `emit` after `Request`, if the app's effect has a render variant
    /// (or, with `nested`, a nested effect has one, see
    /// [`emits_core`](Self::emits_core)).
    fn at_request<Language: Requalify>(
        &self,
        ctx: &EmitContext,
        nested: bool,
        emit: impl FnOnce(&Matched<'_>) -> io::Result<()>,
    ) -> io::Result<()> {
        self.root_effect
            .after_request::<Language>(&self.effects, ctx, |m| {
                if self.emits_core(nested) {
                    emit(m)
                } else {
                    Ok(())
                }
            })
    }

    /// Whether `Core` is emitted into the module `config` describes. That is
    /// the module of `Request`, because `Core` is written after `Request`.
    ///
    /// `Core` itself lands in the right place without asking, because
    /// `after_type` only writes it for `Request`. The module-level hooks are
    /// called for every module, though, and only this one declares
    /// `CoreBridge`. An `FfiBridge` or an import anywhere else is not merely
    /// untidy: the companion file names `CoreBridge`, so it does not compile.
    ///
    /// The package-level `manifest_dependencies` hooks keep using the unscoped
    /// `emits_core`. A manifest describes a whole package, the installers
    /// write one for each package, and the hook gets no module config to
    /// scope by.
    fn emits_core_in(&self, config: &CodeGeneratorConfig, nested: bool) -> bool {
        self.emits_core(nested) && self.root_effect.generates_request(config)
    }

    /// The app's event, view model and effect enum, as `Format::TypeName` in
    /// registry spelling. The list is empty for any module other than the one
    /// that gets `Core`.
    ///
    /// `Core` refers to the event, the view model and the handler API of the
    /// effect. Nothing else in the module needs to refer to them, so without
    /// this list the module does not import their namespaces.
    fn referenced(&self, config: &CodeGeneratorConfig, nested: bool) -> Vec<Format> {
        if !self.emits_core_in(config, nested) {
            return vec![];
        }
        vec![
            Format::TypeName(self.app.event.clone()),
            Format::TypeName(self.app.view_model.clone()),
            Format::TypeName(self.root_effect.name.clone()),
        ]
    }

    /// Whether the handler plugin imports the TypeScript serializer into the
    /// module that `config` describes. It does that in the module of the
    /// effect, if the dispatcher serializes an output.
    fn handler_imports_serializer(&self, config: &CodeGeneratorConfig) -> bool {
        serializes_output(&self.effects) && config.generates(&self.root_effect.name)
    }

    /// The bridge configuration, if there is a `Core` for a bridge to belong
    /// to.
    fn ffi(&self, nested: bool) -> Option<&BoltFfi> {
        self.ffi.as_ref().filter(|_| self.emits_core(nested))
    }
}

/// Render a companion file's body into a string, indented the way the module
/// it sits beside is.
fn render(
    config: &CodeGeneratorConfig,
    write: impl FnOnce(&mut dyn IndentWrite) -> io::Result<()>,
) -> io::Result<String> {
    let mut buffer = Vec::new();
    {
        let mut w = IndentedWriter::new(&mut buffer, config.indent());
        write(&mut w)?;
    }
    String::from_utf8(buffer).map_err(io::Error::other)
}

impl EmitterPlugin<Swift> for CorePlugin {
    fn referenced_formats(&self, config: &CodeGeneratorConfig) -> Vec<Format> {
        self.referenced(config, true)
    }

    /// `Core` is `@Observable`, which lives in the `Observation` framework and
    /// is not implicitly available.
    ///
    /// The FFI module is deliberately *not* imported here: only `FfiBridge`
    /// names it, and that lives in its own file.
    fn imports(&self, config: &CodeGeneratorConfig) -> Vec<String> {
        if !self.emits_core_in(config, true) {
            return vec![];
        }
        vec!["Observation".to_string()]
    }

    fn after_type(&self, w: &mut dyn IndentWrite, ctx: &EmitContext) -> io::Result<()> {
        self.at_request::<Swift>(ctx, true, |m| {
            swift::emit(
                w,
                m,
                &self.nested_render_paths(),
                &self.app::<Swift>(ctx.config),
                ctx.config,
                self.ffi(true),
            )
        })
    }

    fn companion_files(&self, config: &CodeGeneratorConfig) -> Vec<CompanionFile> {
        if !self.emits_core_in(config, true) {
            return vec![];
        }
        let Some(ffi) = self.ffi(true) else {
            return vec![];
        };
        let Some(swift) = ffi.swift_ffi() else {
            return vec![];
        };

        swift::ffi_bridge(swift, ffi.class_name(), config).map_or_else(
            |_| vec![],
            |contents| {
                vec![CompanionFile::new(
                    format!("{FFI_BRIDGE_FILE}.swift"),
                    // `Data` is Foundation's; `CoreFfi` is the FFI module's.
                    vec!["Foundation".to_string(), swift.module.clone()],
                    contents,
                )]
            },
        )
    }

    /// The generated package has to depend on the package the bindings are in.
    fn manifest_dependencies(&self) -> Vec<String> {
        self.ffi(true)
            .and_then(BoltFfi::swift_ffi)
            .map(|swift| vec![format!(r#".package(path: "{}")"#, swift.package_path)])
            .unwrap_or_default()
    }

    /// …and the generated target has to depend on its product: the target
    /// `Core` is in, which is the only one that names the bridge.
    fn target_dependencies(&self, config: &CodeGeneratorConfig) -> Vec<String> {
        if !self.emits_core_in(config, true) {
            return vec![];
        }
        self.ffi(true)
            .and_then(BoltFfi::swift_ffi)
            .map(|swift| {
                vec![format!(
                    r#".product(name: "{}", package: "{}")"#,
                    swift.product,
                    swift::package_name(&swift.package_path)
                )]
            })
            .unwrap_or_default()
    }
}

impl EmitterPlugin<Kotlin> for CorePlugin {
    fn referenced_formats(&self, config: &CodeGeneratorConfig) -> Vec<Format> {
        self.referenced(config, false)
    }

    fn imports(&self, config: &CodeGeneratorConfig) -> Vec<String> {
        if !self.emits_core_in(config, false) {
            return vec![];
        }
        [
            "import kotlinx.coroutines.CoroutineScope",
            "import kotlinx.coroutines.launch",
            "import kotlinx.coroutines.flow.MutableStateFlow",
            "import kotlinx.coroutines.flow.StateFlow",
            "import kotlinx.coroutines.flow.asStateFlow",
        ]
        .iter()
        .map(ToString::to_string)
        .collect()
    }

    fn after_type(&self, w: &mut dyn IndentWrite, ctx: &EmitContext) -> io::Result<()> {
        self.at_request::<Kotlin>(ctx, false, |m| {
            kotlin::emit(
                w,
                m,
                &self.app::<Kotlin>(ctx.config),
                ctx.config,
                self.ffi(false),
            )
        })
    }

    fn companion_files(&self, config: &CodeGeneratorConfig) -> Vec<CompanionFile> {
        if !self.emits_core_in(config, false) {
            return vec![];
        }
        let Some(ffi) = self.ffi(false) else {
            return vec![];
        };
        let Some(kotlin) = ffi.kotlin_ffi() else {
            return vec![];
        };

        kotlin::ffi_bridge(ffi.class_name(), config).map_or_else(
            |_| vec![],
            |contents| {
                // `CoreFfi` resolves without an import when BoltFFI generated
                // it into the package the types are generated into.
                let imports = kotlin
                    .package
                    .iter()
                    .filter(|package| *package != config.module_name())
                    .map(|package| format!("import {package}.{}", ffi.class_name()))
                    .collect();

                vec![CompanionFile::new(
                    format!("{FFI_BRIDGE_FILE}.kt"),
                    imports,
                    contents,
                )]
            },
        )
    }
}

impl EmitterPlugin<TypeScript> for CorePlugin {
    fn referenced_formats(&self, config: &CodeGeneratorConfig) -> Vec<Format> {
        self.referenced(config, false)
    }

    fn imports(&self, config: &CodeGeneratorConfig) -> Vec<String> {
        if !self.emits_core_in(config, false) {
            return vec![];
        }
        let path = bincode_import_path(config);
        // TypeScript imports are written verbatim, so only ask for the
        // serializer if the handler plugin has not already imported it.
        let mut imports = vec![format!(
            r#"import {{ BincodeDeserializer }} from "{path}";"#
        )];
        if !self.handler_imports_serializer(config) {
            imports.push(format!(r#"import {{ BincodeSerializer }} from "{path}";"#));
        }
        // The whole namespace, because the module's `initialized` promise is
        // not in its type declarations.
        if let Some(ts) = self.ffi(false).and_then(BoltFfi::typescript_ffi) {
            imports.push(format!(
                r#"import * as boltffi from "{}";"#,
                ts.package.clone()
            ));
        }
        imports
    }

    /// TypeScript generates one file per module, so `FfiBridge` goes in beside
    /// `Core` rather than into a companion file.
    fn after_type(&self, w: &mut dyn IndentWrite, ctx: &EmitContext) -> io::Result<()> {
        self.at_request::<TypeScript>(ctx, false, |m| {
            typescript::emit(
                w,
                m,
                &self.app::<TypeScript>(ctx.config),
                ctx.config,
                self.ffi(false),
            )
        })
    }

    fn manifest_dependencies(&self) -> Vec<String> {
        self.ffi(false)
            .map(BoltFfi::typescript_manifest_dependencies)
            .unwrap_or_default()
    }
}

impl EmitterPlugin<CSharp> for CorePlugin {
    fn referenced_formats(&self, config: &CodeGeneratorConfig) -> Vec<Format> {
        self.referenced(config, false)
    }

    /// `Core` raises `PropertyChanged`, so it needs the interface, the delegate
    /// and the event args.
    fn imports(&self, config: &CodeGeneratorConfig) -> Vec<String> {
        if !self.emits_core_in(config, false) {
            return vec![];
        }
        vec!["using System.ComponentModel;".to_string()]
    }

    fn after_type(&self, w: &mut dyn IndentWrite, ctx: &EmitContext) -> io::Result<()> {
        self.at_request::<CSharp>(ctx, false, |m| {
            csharp::emit(
                w,
                m,
                &self.app::<CSharp>(ctx.config),
                ctx.config,
                self.ffi(false),
            )
        })
    }

    fn companion_files(&self, config: &CodeGeneratorConfig) -> Vec<CompanionFile> {
        if !self.emits_core_in(config, false) {
            return vec![];
        }
        let Some(ffi) = self.ffi(false) else {
            return vec![];
        };
        let Some(csharp) = ffi.csharp_ffi() else {
            return vec![];
        };

        csharp::ffi_bridge(ffi.class_name(), config).map_or_else(
            |_| vec![],
            |contents| {
                // The module header already declares the generated namespace,
                // so a `using` is needed only for another one.
                let module =
                    facet_generate::generation::csharp::namespace_name(config.module_name());
                let imports = csharp
                    .namespace
                    .iter()
                    .filter(|ns| **ns != module)
                    .map(|ns| format!("using {ns};"))
                    .collect();

                vec![CompanionFile::new(
                    format!("{FFI_BRIDGE_FILE}.cs"),
                    imports,
                    contents,
                )]
            },
        )
    }

    fn manifest_dependencies(&self) -> Vec<String> {
        self.ffi(false)
            .map(BoltFfi::csharp_manifest_dependencies)
            .unwrap_or_default()
    }
}
