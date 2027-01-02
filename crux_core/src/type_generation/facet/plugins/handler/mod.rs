//! Emits the effect handler API: a sink for streams, a handler protocol /
//! interface the shell implements, and a dispatcher that resolves requests.
//!
//! The point of the generated dispatcher is that a shell never calls `resolve`
//! itself, so it cannot resolve the wrong number of times or with bytes of the
//! wrong type. A notification is not resolved at all, a request is resolved
//! once with the value the handler returned, and each item a stream's sink
//! receives is one resolution.
//!
//! Operations that declare no kind keep the old shape: the handler method is
//! handed the request id and a `resolve` callback taking raw bytes.
//!
//! Each handler method carries the doc comment of its operation type. Thus the
//! contract that a capability writes on its operation in Rust reaches the
//! shell author in each language.
//!
//! There are two plugins, because the handler API goes in two modules:
//!
//! * [`EffectHandlerPlugin`] writes the handler API, with the `dispatch(effect,
//!   id)` method of `EffectDispatcher`. Attach it to the module of the effect.
//! * [`DispatchRequestPlugin`] writes the `dispatch(request)` entry point, which
//!   calls that method. Attach it to the module of `Request`.
//!
//! `dispatch(request)` is an extension in Swift, an extension function in Kotlin
//! and an extension method in C#. TypeScript has no extension methods, so there
//! `dispatch` is overloaded in the class instead, and the second plugin does not
//! exist. The overload takes any value that has an `id` and an `effect`, so the
//! module of the effect does not refer to `Request`.
//!
//! If the app puts variants into handler groups with
//! `#[typegen(group = "Name")]`, the plugin also emits a `<Name>Handler` for
//! each group. `EffectHandler` then extends the group handlers and declares
//! only the methods of the variants in no group. The plugin also emits a way
//! to forward the methods of each group to a handler for that group:
//! `GroupedEffectHandler` in Swift, `IGroupedEffectHandler` in C# and
//! `groupedEffectHandler` in TypeScript. Kotlin uses class delegation for
//! this. Without groups, the output does not change.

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

use super::{AppEffect, bincode_import_path};

/// Emits `EffectSink`, `EffectHandler` and `EffectDispatcher` in the module of
/// the effect.
#[derive(Debug, Clone)]
pub struct EffectHandlerPlugin {
    effect: AppEffect,
}

impl EffectHandlerPlugin {
    pub fn new(effect: &AppEffect) -> Self {
        Self {
            effect: effect.clone(),
        }
    }

    /// The formats that the handler API uses. The generator imports and declares
    /// what these formats need:
    ///
    /// * The output formats that the dispatcher serializes. The effect enum
    ///   refers to its operations but not to their outputs, so the generator does
    ///   not see an output that only the handler API uses. Without the list, the
    ///   module does not import the namespace of that output, and does not
    ///   declare what its format needs (for example, the TypeScript `Optional`
    ///   alias and the bincode functions for an option).
    /// * `Format::U32`, because the handler API writes the id of a request as a
    ///   `u32`. Without it, a TypeScript module with no `u32` field does not
    ///   declare the `uint32` alias. The other languages have a built-in type,
    ///   so the format changes nothing there.
    fn referenced(&self) -> Vec<Format> {
        let mut formats = self.effect.output_formats();
        if !formats.contains(&Format::U32) {
            formats.push(Format::U32);
        }
        formats
    }
}

impl EmitterPlugin<Swift> for EffectHandlerPlugin {
    fn module_of(&self) -> Option<&QualifiedTypeName> {
        Some(&self.effect.name)
    }

    fn references(&self, _config: &CodeGeneratorConfig) -> Vec<Format> {
        self.referenced()
    }

    fn module_items(&self, module: &ModuleView) -> Result<Vec<Item>, GenerationError> {
        let config = module.config();
        let effect = self.effect.qualified_for::<Swift>(config);
        Ok(swift::items(&effect, config))
    }
}

impl EmitterPlugin<Kotlin> for EffectHandlerPlugin {
    fn module_of(&self) -> Option<&QualifiedTypeName> {
        Some(&self.effect.name)
    }

    fn references(&self, _config: &CodeGeneratorConfig) -> Vec<Format> {
        self.referenced()
    }

    fn module_items(&self, module: &ModuleView) -> Result<Vec<Item>, GenerationError> {
        let config = module.config();
        let effect = self.effect.qualified_for::<Kotlin>(config);
        Ok(kotlin::items(&effect, config))
    }
}

impl EmitterPlugin<TypeScript> for EffectHandlerPlugin {
    fn module_of(&self) -> Option<&QualifiedTypeName> {
        Some(&self.effect.name)
    }

    fn check(&self, module: &ModuleView) -> Result<(), GenerationError> {
        typescript::check(&self.effect, module.registry())
    }

    fn references(&self, _config: &CodeGeneratorConfig) -> Vec<Format> {
        self.referenced()
    }

    /// The dispatcher serializes the output of each request and stream.
    fn imports(&self, config: &CodeGeneratorConfig) -> Vec<String> {
        if self.effect.output_formats().is_empty() {
            return vec![];
        }
        let path = bincode_import_path(config);
        vec![format!(r#"import {{ BincodeSerializer }} from "{path}";"#)]
    }

    fn module_items(&self, module: &ModuleView) -> Result<Vec<Item>, GenerationError> {
        let config = module.config();
        let effect = self.effect.qualified_for::<TypeScript>(config);
        Ok(typescript::items(&effect, config))
    }
}

impl EmitterPlugin<CSharp> for EffectHandlerPlugin {
    fn module_of(&self) -> Option<&QualifiedTypeName> {
        Some(&self.effect.name)
    }

    fn check(&self, _module: &ModuleView) -> Result<(), GenerationError> {
        csharp::check(&self.effect)
    }

    fn references(&self, _config: &CodeGeneratorConfig) -> Vec<Format> {
        self.referenced()
    }

    fn imports(&self, _config: &CodeGeneratorConfig) -> Vec<String> {
        let mut imports = vec!["using System;".to_string()];
        if self.effect.has_request() {
            imports.push("using System.Threading.Tasks;".to_string());
        }
        imports
    }

    fn module_items(&self, module: &ModuleView) -> Result<Vec<Item>, GenerationError> {
        let config = module.config();
        let effect = self.effect.qualified_for::<CSharp>(config);
        Ok(csharp::items(&effect, config))
    }
}

/// Emits the `dispatch(request)` entry point of the dispatcher of `effect`
/// in the module of `Request`.
#[derive(Debug, Clone)]
pub struct DispatchRequestPlugin {
    /// The registry name of the effect enum. The dispatcher is in the same
    /// namespace.
    effect: QualifiedTypeName,
    /// The registry name of `Request`.
    request: QualifiedTypeName,
}

impl DispatchRequestPlugin {
    pub fn new(effect: &AppEffect, request: &QualifiedTypeName) -> Self {
        Self {
            effect: effect.name.clone(),
            request: request.clone(),
        }
    }

    /// The effect enum, so that the module imports the namespace of the
    /// dispatcher.
    fn referenced(&self) -> Vec<Format> {
        vec![Format::TypeName(self.effect.clone())]
    }
}

impl EmitterPlugin<Swift> for DispatchRequestPlugin {
    fn module_of(&self) -> Option<&QualifiedTypeName> {
        Some(&self.request)
    }

    fn references(&self, _config: &CodeGeneratorConfig) -> Vec<Format> {
        self.referenced()
    }

    fn module_items(&self, module: &ModuleView) -> Result<Vec<Item>, GenerationError> {
        Ok(vec![swift::dispatch_request(
            &self.effect.namespace,
            module.config(),
        )])
    }
}

impl EmitterPlugin<Kotlin> for DispatchRequestPlugin {
    fn module_of(&self) -> Option<&QualifiedTypeName> {
        Some(&self.request)
    }

    fn references(&self, _config: &CodeGeneratorConfig) -> Vec<Format> {
        self.referenced()
    }

    fn module_items(&self, module: &ModuleView) -> Result<Vec<Item>, GenerationError> {
        Ok(vec![kotlin::dispatch_request(
            &self.effect.namespace,
            module.config(),
        )])
    }
}

impl EmitterPlugin<CSharp> for DispatchRequestPlugin {
    fn module_of(&self) -> Option<&QualifiedTypeName> {
        Some(&self.request)
    }

    fn references(&self, _config: &CodeGeneratorConfig) -> Vec<Format> {
        self.referenced()
    }

    fn module_items(&self, module: &ModuleView) -> Result<Vec<Item>, GenerationError> {
        Ok(vec![csharp::dispatch_request(
            &self.effect.namespace,
            module.config(),
        )])
    }
}
