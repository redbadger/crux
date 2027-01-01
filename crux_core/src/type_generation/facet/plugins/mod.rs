//! The `EmitterPlugin`s Crux adds on top of facet-generate's
//! [`BincodePlugin`](facet_generate::generation::bincode::BincodePlugin).
//!
//! Each plugin belongs to one module, which its `module_of` hook gives:
//!
//! | Plugin | Module | Items |
//! |---|---|---|
//! | [`OperationKindPlugin`] | of the effect | `OperationKind`, and the accessor that answers "how many times does the shell resolve this effect?" |
//! | [`EffectHandlerPlugin`] | of the effect | `EffectSink`, `EffectHandler` and `EffectDispatcher`. The shell writes the handler, and the dispatcher resolves the requests. |
//! | [`DispatchRequestPlugin`] | of `Request` | the `dispatch(request)` entry point of the dispatcher |
//! | [`CorePlugin`] | of `Request` | `CoreBridge` and `Core`, the loop that carries events into the core, requests out of it, and the view back to the shell |
//!
//! `Request` is always in ROOT, but the app can put its effect in a namespace,
//! and code in a namespace cannot refer to ROOT. When the effect is in ROOT,
//! both are the same module.
//!
//! The one exception to the items is C#, where the operation-kind accessor is a
//! property *inside* the `Effect` record and so goes through `type_body`. The
//! emitter does not declare the record `partial`, so it cannot be re-opened from
//! outside.

mod core;
mod handler;
mod naming;
mod operation_kind;
#[cfg(test)]
mod tests;

use facet_generate::{
    Registry,
    generation::{
        CodeGeneratorConfig,
        code::{Code, code},
        plugin::Requalify,
        typescript,
    },
    reflection::format::{ContainerFormat, EnumFormat, Format, QualifiedTypeName, VariantFormat},
};

pub(super) use core::CorePlugin;
pub(super) use handler::{DispatchRequestPlugin, EffectHandlerPlugin};
pub(super) use operation_kind::OperationKindPlugin;

pub use naming::{generates_namespace, lower_camel, qualify_for_namespace};

use super::{EffectMeta, EffectVariantMeta};
use crate::OperationKind;

/// The generated Swift package manifest does not declare platforms, so it
/// defaults to a deployment target older than Swift concurrency. Requests are
/// dispatched in a `Task`, so the generated API has to say when it is
/// available.
pub const SWIFT_AVAILABILITY: Code =
    code! { @available(macOS 10.15, iOS 13.0, tvOS 13.0, watchOS 6.0, *) };

/// `Core` publishes its view model through the `Observation` framework, which
/// arrived later than Swift concurrency, so it alone carries a higher bar than
/// [`SWIFT_AVAILABILITY`].
pub const SWIFT_OBSERVABLE_AVAILABILITY: Code =
    code! { @available(macOS 14.0, iOS 17.0, tvOS 17.0, watchOS 10.0, *) };

/// The effect of the app: the variants of its enum from the registry, each
/// paired with what the operation declares.
#[derive(Debug, Clone)]
pub struct AppEffect {
    /// The registry name of the enum.
    pub name: QualifiedTypeName,
    pub variants: Vec<Variant>,
}

/// One variant of an [`AppEffect`].
#[derive(Debug, Clone)]
pub struct Variant {
    /// The variant name the emitters use, after any rename.
    pub name: String,
    /// The kind the operation declares, or `None` for a legacy operation whose
    /// kind is decided by the call site.
    pub kind: Option<OperationKind>,
    /// The type the request resolves with. `None` for a notification, which is
    /// not resolved, and for an operation that declares no kind, which the shell
    /// resolves with bytes that it makes itself.
    pub output: Option<Format>,
    /// The operation type the variant carries.
    pub operation: Format,
    /// Whether the operation is `crux_core::render::RenderOperation`, which the
    /// generated `Core` handles itself.
    pub render: bool,
    /// The doc comment of the operation type, which the handler method
    /// carries.
    pub doc: Vec<String>,
    /// The handler group of the variant, or `None` if it is in no group.
    pub group: Option<String>,
}

/// One handler group of an effect, with the variants in it.
#[derive(Debug)]
pub struct Member<'a> {
    /// The group name.
    pub name: &'a str,
    /// The variants in this group, in declaration order. Never the render
    /// variant.
    pub variants: Vec<&'a Variant>,
}

impl Member<'_> {
    /// The name of the handler protocol or interface, without the `I` prefix
    /// of C#.
    pub fn handler(&self) -> String {
        format!("{}Handler", self.name)
    }

    /// The phrase for the group in an error about the name of its handler.
    pub fn origin(&self) -> String {
        format!("the effect group `{}`", self.name)
    }

    /// The name of the property or parameter that holds the handler of this
    /// group, before a language escapes it.
    pub fn parameter(&self) -> String {
        lower_camel(self.name)
    }
}

impl AppEffect {
    /// Returns `None` if `registry` has no enum for `effect`, or if a variant of
    /// one does not match a variant of the other. The generated `switch` must
    /// have every variant.
    pub fn new(registry: &Registry, effect: &EffectMeta) -> Option<Self> {
        let ContainerFormat::Enum(EnumFormat { variants, .. }) = registry.get(&effect.effect)?
        else {
            return None;
        };
        if effect.variants.len() != variants.len() {
            return None;
        }
        let variants = effect
            .variants
            .iter()
            .map(|meta| {
                let registered = variants.get(&u32::try_from(meta.index).ok()?)?;
                let VariantFormat::NewType(operation) = &registered.value else {
                    return None;
                };
                Some(Variant {
                    name: registered.name.clone(),
                    kind: meta.kind,
                    output: output_of(meta).cloned(),
                    operation: operation.as_ref().clone(),
                    render: meta.render,
                    doc: meta.doc.clone(),
                    group: meta.group.clone(),
                })
            })
            .collect::<Option<_>>()?;

        Some(Self {
            name: effect.effect.clone(),
            variants,
        })
    }

    /// The effect, with each operation and output as `Language` refers to it in
    /// the module of `config`.
    pub fn qualified_for<Language: Requalify>(&self, config: &CodeGeneratorConfig) -> Self {
        let mut effect = self.clone();
        for variant in &mut effect.variants {
            Language::requalify_format(config, &mut variant.operation);
            if let Some(output) = &mut variant.output {
                Language::requalify_format(config, output);
            }
        }
        effect
    }

    /// The output format of each request and stream, once each.
    ///
    /// The generated dispatcher serializes each of these formats. A module must
    /// declare what a format needs (for example, the TypeScript `Optional` alias
    /// and the bincode functions for an option), even if no type of the module has
    /// a field of that format.
    pub fn output_formats(&self) -> Vec<Format> {
        let mut formats: Vec<Format> = Vec::new();
        for format in self.variants.iter().filter_map(|v| v.output.as_ref()) {
            if !formats.contains(format) {
                formats.push(format.clone());
            }
        }
        formats
    }

    /// Whether the handler has an asynchronous method, which is what needs
    /// `Task` imported in C#.
    pub fn has_request(&self) -> bool {
        self.variants
            .iter()
            .any(|variant| variant.kind == Some(OperationKind::Request))
    }

    /// The variant carrying `RenderOperation`, if the effect has one.
    ///
    /// The generated `Core` is only emitted for an effect that has one, since
    /// its whole job is to own the view loop.
    pub fn render_variant(&self) -> Option<&Variant> {
        self.variants.iter().find(|variant| variant.render)
    }

    /// The handler groups of the effect, in the order in which each group
    /// first appears in the effect.
    ///
    /// The list is empty if no variant is in a group. In that case the handler
    /// API is the same as without groups.
    pub fn members(&self) -> Vec<Member<'_>> {
        let mut members: Vec<Member<'_>> = Vec::new();
        for variant in &self.variants {
            let Some(name) = variant.group.as_deref() else {
                continue;
            };
            if let Some(member) = members.iter_mut().find(|member| member.name == name) {
                member.variants.push(variant);
            } else {
                members.push(Member {
                    name,
                    variants: vec![variant],
                });
            }
        }
        members
    }

    /// The variants in no group, in declaration order. This includes the
    /// render variant. `EffectHandler` declares these methods itself.
    pub fn ungrouped(&self) -> impl Iterator<Item = &Variant> {
        self.variants
            .iter()
            .filter(|variant| variant.group.is_none())
    }
}

/// The output format to generate a signature from.
///
/// A notification is never resolved, and an operation that declares no kind is
/// resolved by the shell with bytes it produces itself, so neither has an
/// output the generated API names.
const fn output_of(meta: &EffectVariantMeta) -> Option<&Format> {
    match (&meta.output, meta.kind) {
        (Some(format), Some(OperationKind::Request | OperationKind::Stream)) => Some(format),
        _ => None,
    }
}

/// Where the TypeScript bincode runtime lives: `./bincode`, or the
/// [`import_path`](typescript::import_path) of the external package for the
/// `bincode` namespace. The import then agrees with the dependency in
/// `package.json`.
pub fn bincode_import_path(config: &CodeGeneratorConfig) -> String {
    config
        .external_packages()
        .get("bincode")
        .map_or_else(|| "./bincode".to_string(), typescript::import_path)
}
