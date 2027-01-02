//! Emits the `OperationKind` type and the accessor that reports which kind an
//! effect is.
//!
//! The kind is static per operation, so it costs nothing on the wire: the
//! shell reads it off the effect it already has, and knows whether to resolve
//! the request never, once, or many times.

mod csharp;
mod kotlin;
mod swift;
mod typescript;

use facet_generate::{
    generation::{
        GenerationError,
        code::Code,
        csharp::CSharp,
        kotlin::Kotlin,
        plugin::{EmitContext, EmitterPlugin, Item, ModuleView},
        swift::Swift,
        typescript::TypeScript,
    },
    reflection::format::QualifiedTypeName,
};

use super::AppEffect;

/// Emits `OperationKind` and the accessor of the effect in the module of the
/// effect.
#[derive(Debug, Clone)]
pub struct OperationKindPlugin {
    effect: AppEffect,
}

impl OperationKindPlugin {
    pub fn new(effect: &AppEffect) -> Self {
        Self {
            effect: effect.clone(),
        }
    }
}

impl EmitterPlugin<Swift> for OperationKindPlugin {
    fn module_of(&self) -> Option<&QualifiedTypeName> {
        Some(&self.effect.name)
    }

    fn module_items(&self, _module: &ModuleView) -> Result<Vec<Item>, GenerationError> {
        Ok(swift::items(&self.effect))
    }
}

impl EmitterPlugin<Kotlin> for OperationKindPlugin {
    fn module_of(&self) -> Option<&QualifiedTypeName> {
        Some(&self.effect.name)
    }

    fn module_items(&self, _module: &ModuleView) -> Result<Vec<Item>, GenerationError> {
        Ok(kotlin::items(&self.effect))
    }
}

impl EmitterPlugin<TypeScript> for OperationKindPlugin {
    fn module_of(&self) -> Option<&QualifiedTypeName> {
        Some(&self.effect.name)
    }

    fn module_items(&self, _module: &ModuleView) -> Result<Vec<Item>, GenerationError> {
        Ok(typescript::items(&self.effect))
    }
}

impl EmitterPlugin<CSharp> for OperationKindPlugin {
    fn module_of(&self) -> Option<&QualifiedTypeName> {
        Some(&self.effect.name)
    }

    fn check(&self, _module: &ModuleView) -> Result<(), GenerationError> {
        csharp::check(&self.effect)
    }

    fn module_items(&self, _module: &ModuleView) -> Result<Vec<Item>, GenerationError> {
        Ok(vec![csharp::kind()])
    }

    /// C# gets the accessor as a property on the `Effect` record itself. The
    /// emitter does not declare that record `partial`, so a property cannot be
    /// added from outside the way Swift and Kotlin extensions do.
    fn type_body(&self, ctx: &EmitContext) -> Code {
        if ctx.container.name != &self.effect.name {
            return Code::default();
        }
        csharp::accessor(&self.effect, ctx)
    }
}
