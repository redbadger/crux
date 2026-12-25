//! The `EmitterPlugin`s Crux adds on top of facet-generate's
//! [`BincodePlugin`](facet_generate::generation::bincode::BincodePlugin).
//!
//! * [`OperationKindPlugin`] emits the `OperationKind` type and the accessor that
//!   answers "how many times does the shell resolve this effect?".
//! * [`EffectHandlerPlugin`] emits `EffectSink`, `EffectHandler` and
//!   `EffectDispatcher`. The shell writes the handler, and the dispatcher
//!   resolves the requests.
//! * [`CorePlugin`] emits `CoreBridge` and `Core`, the loop that carries
//!   events into the core, requests out of it, and the view back to the shell.
//!
//! They write everything through the `after_type` hook, after one of two
//! containers:
//!
//! * After the app's effect enum (see [`Matched`]), in the module of the
//!   effect: `OperationKind`, `EffectSink`, `EffectHandler` and
//!   `EffectDispatcher` with its `dispatch(effect, id)` entry point. None of
//!   these refer to `Request`.
//! * After `Request` (see [`RootEffect`]), in the module of `Request`: the
//!   `dispatch(request)` entry point, `CoreBridge` and `Core`, which all refer
//!   to `Request`.
//!
//! `Request` is always in ROOT, but the app can put its effect in a namespace,
//! and code in a namespace cannot refer to ROOT. When the effect is in ROOT,
//! both lists go into the same module.
//!
//! The one exception is C#, where the operation-kind accessor is a property
//! *inside* the `Effect` record and so goes through `type_body`. The emitter
//! does not declare the record `partial`, so it cannot be re-opened from
//! outside.

mod core;
mod handler;
mod naming;
mod operation_kind;
#[cfg(test)]
mod tests;

use std::{collections::BTreeMap, io};

use facet_generate::{
    generation::{
        CodeGeneratorConfig,
        plugin::{EmitContext, Requalify},
        typescript,
    },
    reflection::format::{
        ContainerFormat, Format, Named, Namespace, QualifiedTypeName, VariantFormat,
    },
};

pub(super) use core::{CorePlugin, FFI_BRIDGE_FILE};
pub(super) use handler::{CSHARP_DISPATCH_EXTENSIONS, EffectHandlerPlugin};
pub(super) use operation_kind::OperationKindPlugin;

pub use naming::{generates_namespace, lower_camel, qualify_for_namespace};

use super::{EffectMeta, EffectVariantMeta};
use crate::OperationKind;

/// The generated Swift package manifest does not declare platforms, so it
/// defaults to a deployment target older than Swift concurrency. Requests are
/// dispatched in a `Task`, so the generated API has to say when it is
/// available.
pub const SWIFT_AVAILABILITY: &str = "@available(macOS 10.15, iOS 13.0, tvOS 13.0, watchOS 6.0, *)";

/// `Core` publishes its view model through the `Observation` framework, which
/// arrived later than Swift concurrency, so it alone carries a higher bar than
/// [`SWIFT_AVAILABILITY`].
pub const SWIFT_OBSERVABLE_AVAILABILITY: &str =
    "@available(macOS 14.0, iOS 17.0, tvOS 17.0, watchOS 10.0, *)";

/// One variant of an effect enum, as the plugins see it: the registry's view
/// of the variant (its emitted name and payload type) paired with what the
/// operation declared.
#[derive(Debug, Clone)]
pub struct Variant<'a> {
    /// The variant name the emitters use, after any rename.
    pub name: &'a str,
    /// The kind the operation declares, or `None` for a legacy operation whose
    /// kind is decided by the call site.
    pub kind: Option<OperationKind>,
    /// The type the request resolves with, in the emitter's spelling. `None`
    /// for a notification.
    pub output: Option<Format>,
    /// The operation type the variant carries, from the registry the emitter
    /// has already respelled.
    pub operation: &'a Format,
    /// Whether the operation is `crux_core::render::RenderOperation`, which the
    /// generated `Core` handles itself.
    pub render: bool,
    /// The doc comment of the operation type, which the handler method
    /// carries.
    pub doc: &'a [String],
    /// The handler group of the variant, or `None` if it is in no group.
    pub group: Option<&'a str>,
}

/// One handler group of an effect, with the variants in it.
#[derive(Debug)]
pub struct Member<'a> {
    /// The group name.
    pub name: &'a str,
    /// The variants in this group, in declaration order. Never the render
    /// variant.
    pub variants: Vec<&'a Variant<'a>>,
}

impl Member<'_> {
    /// The name of the handler protocol or interface, without the `I` prefix
    /// of C#.
    pub fn handler(&self) -> String {
        format!("{}Handler", self.name)
    }

    /// The name of the property or parameter that holds the handler of this
    /// group, before a language escapes it.
    pub fn parameter(&self) -> String {
        lower_camel(self.name)
    }
}

/// The effect enum a plugin hook was called for.
#[derive(Debug)]
pub struct Matched<'a> {
    /// The effect enum's emitted name.
    pub name: &'a str,
    /// The namespace of the effect enum, which is also the namespace of its
    /// handler API (see [`qualify_for_namespace`]).
    pub namespace: &'a Namespace,
    /// Whether this is the first registered effect. The `OperationKind` type and
    /// the handler API use fixed names, so they are emitted only once per
    /// generated package.
    pub primary: bool,
    pub variants: Vec<Variant<'a>>,
}

/// Pair the container being emitted with the effect metadata recorded for it,
/// or `None` if this container is not a registered effect enum.
///
/// Every variant has to line up — the generated `switch` is exhaustive, so a
/// half-understood effect is worse than none at all.
///
/// The container's name is still in registry spelling, as the effect metadata
/// is, so that is what they are compared in. Each output, recorded during
/// reflection, is respelled for `Language` here, once.
pub fn matched<'a, Language: Requalify>(
    effects: &'a [EffectMeta],
    ctx: &EmitContext<'a>,
) -> Option<Matched<'a>> {
    let ContainerFormat::Enum(variants, _, _) = ctx.container.format else {
        return None;
    };
    match_effect::<Language>(effects, ctx.container.name, variants, ctx.config)
}

/// Builds the [`Matched`] for the effect enum that the registry calls `name`,
/// from its `registry_variants`. Each output is respelled for the module that
/// `config` describes. Returns `None` in the same cases as [`matched`].
fn match_effect<'a, Language: Requalify>(
    effects: &'a [EffectMeta],
    name: &QualifiedTypeName,
    registry_variants: &'a BTreeMap<u32, Named<VariantFormat>>,
    config: &CodeGeneratorConfig,
) -> Option<Matched<'a>> {
    let index = effects.iter().position(|e| &e.effect == name)?;

    let recorded = &effects[index].variants;
    if recorded.len() != registry_variants.len() {
        return None;
    }

    let mut variants = Vec::with_capacity(recorded.len());
    for meta in recorded {
        let named = registry_variants.get(&u32::try_from(meta.index).ok()?)?;
        let VariantFormat::NewType(operation) = &named.value else {
            return None;
        };
        variants.push(Variant {
            name: named.name.as_str(),
            kind: meta.kind,
            output: output_of(meta).map(|format| {
                let mut format = format.clone();
                Language::requalify_format(config, &mut format);
                format
            }),
            operation: operation.as_ref(),
            render: meta.render,
            doc: &meta.doc,
            group: meta.group.as_deref(),
        });
    }

    Some(Matched {
        name: effects[index].effect.name.as_str(),
        namespace: &effects[index].effect.namespace,
        primary: index == 0,
        variants,
    })
}

/// The app's effect, and the `Request` that carries it to the shell.
///
/// The plugins write `dispatch(request)`, `CoreBridge` and `Core` after
/// `Request`, in its module. The hook sees only `Request` there, so this type
/// carries the effect and its variants.
#[derive(Debug, Clone)]
pub struct RootEffect {
    /// The registry name of the effect enum.
    pub name: QualifiedTypeName,
    /// The variants of the effect enum, as the registry spells them.
    pub variants: BTreeMap<u32, Named<VariantFormat>>,
    /// The registry name of `Request`.
    pub request: QualifiedTypeName,
}

impl RootEffect {
    /// Whether `Request` is in the module that `config` describes.
    pub fn generates_request(&self, config: &CodeGeneratorConfig) -> bool {
        config.generates(&self.request)
    }

    /// Calls `emit` with the effect if `ctx` is for `Request`. For any other
    /// container, it does nothing.
    pub fn after_request<Language: Requalify>(
        &self,
        effects: &[EffectMeta],
        ctx: &EmitContext,
        emit: impl FnOnce(&Matched<'_>) -> io::Result<()>,
    ) -> io::Result<()> {
        if ctx.container.name != &self.request {
            return Ok(());
        }
        let mut variants = self.variants.clone();
        naming::requalify_variants::<Language>(ctx.config, &mut variants);
        match_effect::<Language>(effects, &self.name, &variants, ctx.config)
            .filter(|m| m.primary)
            .map_or(Ok(()), |m| emit(&m))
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

/// The output format of each request and stream of `effect`, once each, in
/// registry spelling.
///
/// The generated dispatcher serializes each of these formats. A module must
/// declare what a format needs (for example, the TypeScript `Optional` alias
/// and the bincode helpers for an option), even if no type of the module has
/// a field of that format. Each type name in a format is a registered type,
/// because the outputs were reflected into the registry in which the effect
/// was recorded.
pub fn output_formats(effect: &EffectMeta) -> Vec<Format> {
    let mut formats: Vec<Format> = Vec::new();
    for format in effect.variants.iter().filter_map(output_of) {
        if !formats.contains(format) {
            formats.push(format.clone());
        }
    }
    formats
}

/// Whether the dispatcher will serialize an output, which is what needs a
/// serializer imported.
pub fn serializes_output(effects: &[EffectMeta]) -> bool {
    effects.first().is_some_and(|effect| {
        effect.variants.iter().any(|variant| {
            matches!(
                variant.kind,
                Some(OperationKind::Request | OperationKind::Stream)
            )
        })
    })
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

impl<'a> Matched<'a> {
    /// The variant carrying `RenderOperation`, if the effect has one.
    ///
    /// The generated `Core` is only emitted for an effect that has one, since
    /// its whole job is to own the view loop.
    pub fn render_variant(&self) -> Option<&Variant<'a>> {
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
            let Some(name) = variant.group else {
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
    pub fn ungrouped(&self) -> impl Iterator<Item = &Variant<'a>> {
        self.variants
            .iter()
            .filter(|variant| variant.group.is_none())
    }
}

impl Variant<'_> {
    /// Whether the shell resolves this request exactly once with a typed
    /// output.
    pub const fn is_request(&self) -> bool {
        matches!(self.kind, Some(OperationKind::Request))
    }

    /// Whether the shell resolves this request many times with a typed output.
    pub const fn is_stream(&self) -> bool {
        matches!(self.kind, Some(OperationKind::Stream))
    }

    /// Whether the operation leaves the kind to the call site, so the shell
    /// gets the raw request id and resolves it by hand.
    pub const fn is_legacy(&self) -> bool {
        self.kind.is_none()
    }
}
