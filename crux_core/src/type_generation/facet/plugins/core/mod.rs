//! Emits the shell's side of the core loop: a byte-level `CoreBridge` the
//! shell implements around its FFI bindings, and a `Core` that drives the loop
//! through it.
//!
//! The loop is the same in every shell and every language — serialize the
//! event, cross the FFI, deserialize the requests, dispatch each one, resolve
//! with what comes back, and go round again — so it is generated rather than
//! written out once per app.
//!
//! `Core` and `CoreBridge` refer to `Request` and `Requests`, so the installer
//! attaches [`CorePlugin`] to the module of `Request`, which is ROOT. They cannot
//! go beside the app's effect, because that effect can be in a namespace, and
//! the module of a namespace cannot refer to ROOT.
//!
//! `Core` owns the render variant: it intercepts it before dispatching,
//! re-reads the view from the bridge and notifies. That is why it is emitted
//! only for an effect that has one, and why the handler's `render` method has a
//! default that does nothing.
//!
//! When the shell tells type generation where `BoltFFI` put its bindings (see
//! [`BoltFfi`]), the adapter between the two is generated as well: an
//! `FfiBridge` implementing `CoreBridge` over `CoreFfi`, and a one-argument
//! `Core` constructor that builds one. `CoreBridge` stays, because it is the
//! seam a fake or an effect router plugs into.

mod csharp;
mod kotlin;
mod swift;
mod typescript;

use facet_generate::{
    generation::{
        CodeGeneratorConfig, GenerationError,
        csharp::CSharp,
        kotlin::Kotlin,
        plugin::{EmitterPlugin, Item, ModuleView},
        swift::Swift,
        typescript::TypeScript,
    },
    reflection::format::{Format, QualifiedTypeName},
};

use super::{AppEffect, Requalify, bincode_import_path};
use crate::type_generation::facet::{AppMeta, BoltFfi};

/// Emits `CoreBridge` and `Core` in the module of `Request`, and `FfiBridge` if
/// the FFI bindings are configured.
#[derive(Debug, Clone)]
pub struct CorePlugin {
    effect: CoreEffect,
    /// The registry name of `Request`.
    request: QualifiedTypeName,
    app: AppMeta,
    ffi: Option<BoltFfi>,
}

/// What `Core` uses from the app's effect.
#[derive(Debug, Clone)]
struct CoreEffect {
    /// The registry name of the effect enum. The handler API is in the same
    /// namespace.
    name: QualifiedTypeName,
    /// The registry name of the variant that `Core` handles itself.
    render_variant: String,
}

impl CorePlugin {
    /// Returns `None` if the effect has no render variant, because `Core` owns
    /// the view loop.
    pub fn new(
        effect: &AppEffect,
        request: &QualifiedTypeName,
        app: AppMeta,
        ffi: Option<BoltFfi>,
    ) -> Option<Self> {
        let effect = CoreEffect {
            name: effect.name.clone(),
            render_variant: effect.render_variant()?.name.clone(),
        };
        Some(Self {
            effect,
            request: request.clone(),
            app,
            ffi,
        })
    }

    /// The app's event, view model and effect enum. `Core` refers to them, and
    /// without this list the module does not import their namespaces.
    fn referenced(&self) -> Vec<Format> {
        [&self.app.event, &self.app.view_model, &self.effect.name]
            .map(|name| Format::TypeName(name.clone()))
            .to_vec()
    }

    /// The name of the FFI class, and what `bindings` gives for one language, if
    /// that language is configured.
    fn ffi_for<'a, Bindings>(
        &'a self,
        bindings: impl FnOnce(&'a BoltFfi) -> Option<&'a Bindings>,
    ) -> Option<(&'a str, &'a Bindings)> {
        let ffi = self.ffi.as_ref()?;
        Some((ffi.class_name(), bindings(ffi)?))
    }
}

impl AppMeta {
    /// The event and the view model, as `Language` refers to them in the module
    /// of `config`.
    fn qualified_for<Language: Requalify>(&self, config: &CodeGeneratorConfig) -> Self {
        Self {
            event: Language::requalify(config, &self.event),
            view_model: Language::requalify(config, &self.view_model),
        }
    }
}

impl EmitterPlugin<Swift> for CorePlugin {
    fn module_of(&self) -> Option<&QualifiedTypeName> {
        Some(&self.request)
    }

    fn references(&self, _config: &CodeGeneratorConfig) -> Vec<Format> {
        self.referenced()
    }

    /// `Core` is `@Observable`, which is in the `Observation` framework.
    fn imports(&self, _config: &CodeGeneratorConfig) -> Vec<String> {
        vec!["Observation".to_string()]
    }

    fn module_items(&self, module: &ModuleView) -> Result<Vec<Item>, GenerationError> {
        Ok(swift::items(self, module.config()))
    }

    /// The generated package depends on the package the bindings are in.
    fn manifest_dependencies(&self) -> Vec<String> {
        self.ffi_for(BoltFfi::swift_ffi)
            .map(|(_, swift)| format!(r#".package(path: "{}")"#, swift.package_path))
            .into_iter()
            .collect()
    }

    /// The target of the module depends on the product of that package.
    fn target_dependencies(&self, _config: &CodeGeneratorConfig) -> Vec<String> {
        self.ffi_for(BoltFfi::swift_ffi)
            .map(|(_, swift)| {
                format!(
                    r#".product(name: "{}", package: "{}")"#,
                    swift.product,
                    swift::package_name(&swift.package_path)
                )
            })
            .into_iter()
            .collect()
    }
}

impl EmitterPlugin<Kotlin> for CorePlugin {
    fn module_of(&self) -> Option<&QualifiedTypeName> {
        Some(&self.request)
    }

    fn references(&self, _config: &CodeGeneratorConfig) -> Vec<Format> {
        self.referenced()
    }

    fn imports(&self, _config: &CodeGeneratorConfig) -> Vec<String> {
        [
            "import kotlinx.coroutines.CoroutineScope",
            "import kotlinx.coroutines.launch",
            "import kotlinx.coroutines.flow.MutableStateFlow",
            "import kotlinx.coroutines.flow.StateFlow",
            "import kotlinx.coroutines.flow.asStateFlow",
        ]
        .map(ToString::to_string)
        .to_vec()
    }

    fn module_items(&self, module: &ModuleView) -> Result<Vec<Item>, GenerationError> {
        Ok(kotlin::items(self, module.config()))
    }
}

impl EmitterPlugin<TypeScript> for CorePlugin {
    fn module_of(&self) -> Option<&QualifiedTypeName> {
        Some(&self.request)
    }

    fn references(&self, _config: &CodeGeneratorConfig) -> Vec<Format> {
        self.referenced()
    }

    fn imports(&self, config: &CodeGeneratorConfig) -> Vec<String> {
        let path = bincode_import_path(config);
        let mut imports = vec![
            format!(r#"import {{ BincodeDeserializer }} from "{path}";"#),
            format!(r#"import {{ BincodeSerializer }} from "{path}";"#),
        ];
        // The whole namespace, because the module's `initialized` promise is
        // not in its type declarations.
        if let Some((_, typescript)) = self.ffi_for(BoltFfi::typescript_ffi) {
            imports.push(format!(
                r#"import * as boltffi from "{}";"#,
                typescript.package
            ));
        }
        imports
    }

    fn module_items(&self, module: &ModuleView) -> Result<Vec<Item>, GenerationError> {
        Ok(typescript::items(self, module.config()))
    }

    fn manifest_dependencies(&self) -> Vec<String> {
        self.ffi
            .as_ref()
            .map(BoltFfi::typescript_manifest_dependencies)
            .unwrap_or_default()
    }
}

impl EmitterPlugin<CSharp> for CorePlugin {
    fn module_of(&self) -> Option<&QualifiedTypeName> {
        Some(&self.request)
    }

    fn references(&self, _config: &CodeGeneratorConfig) -> Vec<Format> {
        self.referenced()
    }

    /// `Core` raises `PropertyChanged`, so it needs the interface, the delegate
    /// and the event args.
    fn imports(&self, _config: &CodeGeneratorConfig) -> Vec<String> {
        vec!["using System.ComponentModel;".to_string()]
    }

    fn module_items(&self, module: &ModuleView) -> Result<Vec<Item>, GenerationError> {
        Ok(csharp::items(self, module.config()))
    }

    fn manifest_dependencies(&self) -> Vec<String> {
        self.ffi
            .as_ref()
            .map(BoltFfi::csharp_manifest_dependencies)
            .unwrap_or_default()
    }
}
