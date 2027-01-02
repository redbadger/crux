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
//! The dispatcher has two entry points. `dispatch(effect, id)` is a method of
//! `EffectDispatcher`, in the module of the effect. `dispatch(request)` calls
//! it, and goes in the module of `Request` (see [`RootEffect`]). It is an
//! extension in Swift, an extension function in Kotlin and an extension method
//! in C#. TypeScript has no extension methods, so there `dispatch` is
//! overloaded in the class instead. The overload takes any value that has an
//! `id` and an `effect`, so the module of the effect does not refer to
//! `Request`.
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
    reflection::format::{Format, Namespace},
};

use super::{
    Matched, Requalify, RootEffect, bincode_import_path, matched, output_formats, serializes_output,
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
    root_effect: Option<RootEffect>,
}

impl EffectHandlerPlugin {
    /// `root_effect` is `None` if no app is registered. Then there is no
    /// `Request`, so the plugin emits no `dispatch(request)` entry point.
    pub fn new(effects: &Arc<[EffectMeta]>, root_effect: Option<RootEffect>) -> Self {
        Self {
            effects: Arc::clone(effects),
            root_effect,
        }
    }

    /// The formats that the handler API uses in the module that `config`
    /// describes. The generator imports and declares what these formats need.
    ///
    /// In the module of the effect, the list holds:
    ///
    /// * The output formats that the dispatcher serializes. These are the
    ///   outputs of the first effect, because the handler API is written after
    ///   that enum. The effect enum refers to its operations but not to their
    ///   outputs, so the generator does not see an output that only the handler
    ///   API uses. Without the list, the module does not import the namespace
    ///   of that output, and does not declare what its format needs (for
    ///   example, the TypeScript `Optional` alias and the bincode helpers for
    ///   an option).
    /// * `Format::U32`, because the handler API writes the id of a request as a
    ///   `u32`. Without it, a TypeScript module with no `u32` field does not
    ///   declare the `uint32` alias. The other languages have a built-in type,
    ///   so the format changes nothing there.
    ///
    /// In the module of `Request`, the list holds the effect enum as a
    /// `Format::TypeName`, because `dispatch(request)` refers to the dispatcher
    /// of the effect.
    ///
    /// SPIKE: nested effects. Every effect in the module counts, because the
    /// Swift plugin emits a handler API for each of them.
    fn referenced(&self, config: &CodeGeneratorConfig) -> Vec<Format> {
        let mut formats: Vec<Format> = Vec::new();
        for effect in self
            .effects
            .iter()
            .filter(|effect| config.generates(&effect.effect))
        {
            for format in output_formats(effect).into_iter().chain([Format::U32]) {
                if !formats.contains(&format) {
                    formats.push(format);
                }
            }
        }
        if let Some(root_effect) = self
            .root_effect
            .as_ref()
            .filter(|root_effect| root_effect.generates_request(config))
        {
            let effect = Format::TypeName(root_effect.name.clone());
            if !formats.contains(&effect) {
                formats.push(effect);
            }
        }
        formats
    }

    /// The handler API uses fixed names, so it is emitted for the first
    /// registered effect only.
    fn matched<'a, Language: Requalify>(&'a self, ctx: &EmitContext<'a>) -> Option<Matched<'a>> {
        matched::<Language>(&self.effects, ctx).filter(|m| m.primary)
    }

    /// The namespace of the dispatcher that `dispatch(request)` calls, if `ctx`
    /// is for `Request`.
    fn dispatcher_at_request(&self, ctx: &EmitContext) -> Option<&Namespace> {
        self.root_effect
            .as_ref()
            .filter(|root_effect| root_effect.is_request(ctx))
            .map(|root_effect| &root_effect.name.namespace)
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

    /// SPIKE: nested effects. Swift emits a handler API for every effect, once
    /// in each namespace, so that a nested effect has its own handler and
    /// dispatcher in its own module.
    fn after_type(&self, w: &mut dyn IndentWrite, ctx: &EmitContext) -> io::Result<()> {
        matched::<Swift>(&self.effects, ctx)
            .filter(|m| m.first_in_namespace)
            .map_or(Ok(()), |m| swift::emit(w, &m, ctx.config))?;
        self.dispatcher_at_request(ctx).map_or(Ok(()), |namespace| {
            swift::emit_dispatch_request(w, namespace, ctx.config)
        })
    }
}

impl EmitterPlugin<Kotlin> for EffectHandlerPlugin {
    fn referenced_formats(&self, config: &CodeGeneratorConfig) -> Vec<Format> {
        self.referenced(config)
    }

    fn after_type(&self, w: &mut dyn IndentWrite, ctx: &EmitContext) -> io::Result<()> {
        self.matched::<Kotlin>(ctx)
            .map_or(Ok(()), |m| kotlin::emit(w, &m, ctx.config))?;
        self.dispatcher_at_request(ctx).map_or(Ok(()), |namespace| {
            kotlin::emit_dispatch_request(w, namespace, ctx.config)
        })
    }
}

impl EmitterPlugin<TypeScript> for EffectHandlerPlugin {
    fn referenced_formats(&self, config: &CodeGeneratorConfig) -> Vec<Format> {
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

    /// The class has a `dispatch` overload that takes a request, so nothing
    /// goes in the module of `Request`.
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
            .map_or(Ok(()), |m| csharp::emit(w, &m, ctx.config))?;
        self.dispatcher_at_request(ctx).map_or(Ok(()), |namespace| {
            csharp::emit_dispatch_request(w, namespace, ctx.config)
        })
    }
}
