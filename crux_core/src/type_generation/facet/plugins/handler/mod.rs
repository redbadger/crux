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
//! The dispatcher has two entry points. `dispatch(effect, id)` is a member of
//! `EffectDispatcher`, in the module of the effect. `dispatch(request)` calls
//! it, and goes in the module of `Request` (see [`RequestSite`]): an extension
//! in Swift, an extension function in Kotlin and an extension method in C#.
//! TypeScript has no extension methods, so there `dispatch` is overloaded in
//! the class. The overload takes any value with the `id` and the `effect` of a
//! request, so the module of the effect does not refer to `Request`.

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
    reflection::format::QualifiedTypeName,
};

use super::{
    Matched, Requalify, RequestSite, bincode_import_path, matched, output_types, serializes_output,
};
use crate::type_generation::facet::EffectMeta;

/// The name of the C# static class that holds the `Dispatch(request)`
/// extension method, in the namespace of `Request`.
pub const CSHARP_DISPATCH_EXTENSIONS: &str = "EffectDispatcherExtensions";

/// Emits `EffectSink`, `EffectHandler` and `EffectDispatcher`, and the
/// `dispatch(request)` entry point of the dispatcher.
#[derive(Debug, Clone)]
pub struct EffectHandlerPlugin {
    effects: Arc<[EffectMeta]>,
    site: Option<RequestSite>,
}

impl EffectHandlerPlugin {
    /// `site` is `None` if no app is registered. Then there is no `Request`,
    /// and the plugin emits no `dispatch(request)` entry point.
    pub fn new(effects: &Arc<[EffectMeta]>, site: Option<RequestSite>) -> Self {
        Self {
            effects: Arc::clone(effects),
            site,
        }
    }

    /// The types that the handler API names, for the module that `config`
    /// describes.
    ///
    /// In the module of the effect, these are the outputs. The effect enum
    /// names the operations itself, so the generator already imports their
    /// namespaces. An output is named only by the handler API, so without this
    /// a namespace that nothing else in the module refers to would not be
    /// imported.
    ///
    /// In the module of `Request`, this is the effect enum, which the
    /// `dispatch(request)` entry point names with its dispatcher.
    ///
    /// SPIKE: nested effects. Every effect in the module counts, because the
    /// Swift plugin emits a handler API for each of them.
    fn referenced(&self, config: &CodeGeneratorConfig) -> Vec<QualifiedTypeName> {
        let mut names: Vec<QualifiedTypeName> = Vec::new();
        for effect in self
            .effects
            .iter()
            .filter(|effect| config.generates(&effect.effect))
        {
            for name in output_types(effect) {
                if !names.contains(&name) {
                    names.push(name);
                }
            }
        }
        if let Some(site) = self.site.as_ref().filter(|site| site.is_module(config))
            && !names.contains(&site.effect)
        {
            names.push(site.effect.clone());
        }
        names
    }

    /// The handler API uses fixed names, so it is emitted for the first
    /// registered effect only.
    fn matched<'a, Language: Requalify>(&'a self, ctx: &EmitContext<'a>) -> Option<Matched<'a>> {
        matched::<Language>(&self.effects, ctx).filter(|m| m.primary)
    }

    /// Calls `emit` for the `dispatch(request)` entry point, if the container
    /// of `ctx` is `Request`.
    fn at_request<Language: Requalify>(
        &self,
        ctx: &EmitContext,
        emit: impl FnOnce(&Matched<'_>) -> io::Result<()>,
    ) -> io::Result<()> {
        self.site.as_ref().map_or(Ok(()), |site| {
            site.emit::<Language>(&self.effects, ctx, emit)
        })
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
    fn referenced_types(&self, config: &CodeGeneratorConfig) -> Vec<QualifiedTypeName> {
        self.referenced(config)
    }

    /// SPIKE: nested effects. Swift emits a handler API for every effect, once
    /// in each namespace, so that a nested effect has its own handler and
    /// dispatcher in its own module.
    fn after_type(&self, w: &mut dyn IndentWrite, ctx: &EmitContext) -> io::Result<()> {
        matched::<Swift>(&self.effects, ctx)
            .filter(|m| m.first_in_namespace)
            .map_or(Ok(()), |m| swift::emit(w, &m, ctx.config))?;
        self.at_request::<Swift>(ctx, |m| swift::emit_dispatch_request(w, m, ctx.config))
    }
}

impl EmitterPlugin<Kotlin> for EffectHandlerPlugin {
    fn referenced_types(&self, config: &CodeGeneratorConfig) -> Vec<QualifiedTypeName> {
        self.referenced(config)
    }

    fn after_type(&self, w: &mut dyn IndentWrite, ctx: &EmitContext) -> io::Result<()> {
        self.matched::<Kotlin>(ctx)
            .map_or(Ok(()), |m| kotlin::emit(w, &m, ctx.config))?;
        self.at_request::<Kotlin>(ctx, |m| kotlin::emit_dispatch_request(w, m, ctx.config))
    }
}

impl EmitterPlugin<TypeScript> for EffectHandlerPlugin {
    fn referenced_types(&self, config: &CodeGeneratorConfig) -> Vec<QualifiedTypeName> {
        self.referenced(config)
    }

    /// The dispatcher serializes the outputs, so the module of the effect
    /// imports the serializer.
    fn imports(&self, config: &CodeGeneratorConfig) -> Vec<String> {
        let in_module = self
            .effects
            .first()
            .is_some_and(|effect| config.generates(&effect.effect));
        if !in_module || !serializes_output(&self.effects) {
            return vec![];
        }
        let path = bincode_import_path(config);
        vec![format!(r#"import {{ BincodeSerializer }} from "{path}";"#)]
    }

    /// The `dispatch` overload of the class serves as the
    /// `dispatch(request)` entry point, so nothing goes in the module of
    /// `Request`.
    fn after_type(&self, w: &mut dyn IndentWrite, ctx: &EmitContext) -> io::Result<()> {
        self.matched::<TypeScript>(ctx)
            .map_or(Ok(()), |m| typescript::emit(w, &m, ctx.config))
    }
}

impl EmitterPlugin<CSharp> for EffectHandlerPlugin {
    fn referenced_types(&self, config: &CodeGeneratorConfig) -> Vec<QualifiedTypeName> {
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
            .map_or(Ok(()), |m| csharp::emit(w, &m, ctx.config))?;
        self.at_request::<CSharp>(ctx, |m| csharp::emit_dispatch_request(w, m, ctx.config))
    }
}
