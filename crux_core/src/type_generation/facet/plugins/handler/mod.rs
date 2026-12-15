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
//! If the app puts variants into handler groups with
//! `#[codegen(group = "Name")]`, the plugin also emits a `<Name>Handler` for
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

use std::{io, sync::Arc};

use facet_generate::{
    generation::{
        CodeGeneratorConfig,
        csharp::CSharp,
        indent::IndentWrite,
        kotlin::Kotlin,
        plugin::{EmitContext, EmitterPlugin},
        swift::Swift,
        typescript::TypeScript,
    },
    reflection::format::Format,
};

use super::{Matched, Requalify, bincode_import_path, matched, output_formats, serializes_output};
use crate::type_generation::facet::EffectMeta;

/// Emits `EffectSink`, `EffectHandler` and `EffectDispatcher`.
#[derive(Debug, Clone)]
pub struct EffectHandlerPlugin {
    effects: Arc<[EffectMeta]>,
}

impl EffectHandlerPlugin {
    pub fn new(effects: &Arc<[EffectMeta]>) -> Self {
        Self {
            effects: Arc::clone(effects),
        }
    }

    /// The output formats that the dispatcher serializes, for the module into
    /// which the handler API is emitted. These are the outputs of the first
    /// effect, because the handler API is written after that enum.
    ///
    /// The effect enum names the operations itself, so the generator already
    /// imports their namespaces. Only the handler API uses an output. Without
    /// this list, the module does not import a namespace of an output that
    /// nothing else in the module uses. The module also does not declare what
    /// an output format needs (for example, the TypeScript `Optional` alias
    /// and the bincode helpers for an option) if no type of the module has a
    /// field of that format.
    fn referenced(&self, config: &CodeGeneratorConfig) -> Vec<Format> {
        self.effects
            .first()
            .filter(|effect| config.generates(&effect.effect))
            .map(output_formats)
            .unwrap_or_default()
    }

    /// The handler API uses fixed names, so it is emitted for the first
    /// registered effect only.
    fn matched<'a, Language: Requalify>(&'a self, ctx: &EmitContext<'a>) -> Option<Matched<'a>> {
        matched::<Language>(&self.effects, ctx).filter(|m| m.primary)
    }

    /// Whether the handler has an asynchronous method, which is what needs
    /// `Task` imported in C#.
    fn has_request(&self) -> bool {
        self.effects.first().is_some_and(|effect| {
            effect
                .variants
                .iter()
                .any(|variant| variant.kind == Some(crate::OperationKind::Request))
        })
    }
}

impl EmitterPlugin<Swift> for EffectHandlerPlugin {
    fn referenced_formats(&self, config: &CodeGeneratorConfig) -> Vec<Format> {
        self.referenced(config)
    }

    fn after_type(&self, w: &mut dyn IndentWrite, ctx: &EmitContext) -> io::Result<()> {
        self.matched::<Swift>(ctx)
            .map_or(Ok(()), |m| swift::emit(w, &m, ctx.config))
    }
}

impl EmitterPlugin<Kotlin> for EffectHandlerPlugin {
    fn referenced_formats(&self, config: &CodeGeneratorConfig) -> Vec<Format> {
        self.referenced(config)
    }

    fn after_type(&self, w: &mut dyn IndentWrite, ctx: &EmitContext) -> io::Result<()> {
        self.matched::<Kotlin>(ctx)
            .map_or(Ok(()), |m| kotlin::emit(w, &m, ctx.config))
    }
}

impl EmitterPlugin<TypeScript> for EffectHandlerPlugin {
    fn referenced_formats(&self, config: &CodeGeneratorConfig) -> Vec<Format> {
        self.referenced(config)
    }

    fn imports(&self, config: &CodeGeneratorConfig) -> Vec<String> {
        if !serializes_output(&self.effects) {
            return vec![];
        }
        let path = bincode_import_path(config);
        vec![format!(r#"import {{ BincodeSerializer }} from "{path}";"#)]
    }

    fn after_type(&self, w: &mut dyn IndentWrite, ctx: &EmitContext) -> io::Result<()> {
        self.matched::<TypeScript>(ctx)
            .map_or(Ok(()), |m| typescript::emit(w, &m, ctx.config))
    }
}

impl EmitterPlugin<CSharp> for EffectHandlerPlugin {
    fn referenced_formats(&self, config: &CodeGeneratorConfig) -> Vec<Format> {
        self.referenced(config)
    }

    fn imports(&self, _config: &CodeGeneratorConfig) -> Vec<String> {
        if self.effects.is_empty() {
            return vec![];
        }
        let mut imports = vec!["using System;".to_string()];
        if self.has_request() {
            imports.push("using System.Threading.Tasks;".to_string());
        }
        imports
    }

    fn after_type(&self, w: &mut dyn IndentWrite, ctx: &EmitContext) -> io::Result<()> {
        self.matched::<CSharp>(ctx)
            .map_or(Ok(()), |m| csharp::emit(w, &m, ctx.config))
    }
}
