//! What type generation knows about an effect enum.
//!
//! `#[effect(facet_typegen)]` records one [`EffectMeta`] per effect enum, via
//! `TypeRegistry::register_effect` (hidden from the API docs) and
//! the [`EffectBuilder`] it returns. The registry itself only knows the shape
//! of the types, so the two facts the plugins need — the
//! [`OperationKind`](crate::OperationKind) each variant declares and the type its
//! request resolves with — have to come from the operation types themselves.

use std::any::TypeId;

use facet::Facet;
use facet_generate::reflection::format::{Doc, Format, QualifiedTypeName};

use super::{TypeGenError, TypeRegistry};
use crate::{OperationKind, capability::Operation};

/// Everything type generation knows about one effect enum, beyond its shape in
/// the registry.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EffectMeta {
    /// The registry name of the effect enum, after any `#[facet(rename)]`.
    pub effect: QualifiedTypeName,
    /// One entry per variant, in declaration order.
    pub variants: Vec<EffectVariantMeta>,
}

impl EffectMeta {
    /// SPIKE: nested effects. Every path from this effect to a render
    /// variant, through the nested effects at any depth, in declaration order.
    ///
    /// A path is the list of Rust variant identifiers from this effect down to
    /// the render variant. The render variant of this effect gives `["Render"]`,
    /// and the render variant of a child in the variant `Account` gives
    /// `["Account", "Render"]`. The generated `Core` treats each path as a
    /// render.
    ///
    /// `effects` must hold the metadata of the nested effects. The `Export` of
    /// a host records them in the same registry, so the effects of one
    /// [`CodeGenerator`](super::CodeGenerator) always do. A nested effect
    /// with no metadata in `effects` gives no paths.
    #[must_use]
    pub fn render_paths<'a>(&'a self, effects: &'a [Self]) -> Vec<Vec<&'a str>> {
        let mut paths = Vec::new();
        for variant in &self.variants {
            if variant.render {
                paths.push(vec![variant.ident.as_str()]);
            } else if let Some(child) = &variant.nested
                && let Some(child) = effects.iter().find(|effect| &effect.effect == child)
            {
                for mut path in child.render_paths(effects) {
                    path.insert(0, variant.ident.as_str());
                    paths.push(path);
                }
            }
        }
        paths
    }
}

/// One variant of an effect enum.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EffectVariantMeta {
    /// The variant's zero-based position, which is also its bincode
    /// discriminant. Used to pair this entry with the registry's own view of
    /// the variant, whose name may have been renamed.
    pub index: usize,
    /// The variant's Rust identifier.
    pub ident: String,
    /// The [`OperationKind`] the operation declares, or `None` for an operation
    /// that leaves the choice to the call site.
    pub kind: Option<OperationKind>,
    /// The format of `Operation::Output`, or `None` for a notification (which
    /// is never resolved, so its `()` output is not worth naming).
    pub output: Option<Format>,
    /// Whether the variant carries [`RenderOperation`](crate::render::RenderOperation).
    ///
    /// The generated `Core` handles that variant itself — it re-reads the view
    /// instead of dispatching — so it has to be able to pick it out.
    pub render: bool,
    /// The doc comment of the operation type, one string for each line.
    ///
    /// The generated `EffectHandler` writes it on the method for this
    /// variant, so that a shell author sees the operation's contract there.
    pub doc: Vec<String>,
    /// SPIKE: nested effects. The registry name of the child effect's FFI enum,
    /// if the variant is marked `#[effect(nested)]`. A nested variant has no
    /// kind and no output of its own.
    pub nested: Option<QualifiedTypeName>,
    /// The handler group of the variant, from `#[typegen(group = "Name")]`,
    /// or `None` if the variant is in no group.
    ///
    /// Type generation emits a `<Name>Handler` for each group. See
    /// [`EffectBuilder::group`].
    pub group: Option<String>,
}

/// Records the variants of one effect enum.
///
/// `TypeRegistry::register_effect` returns it. `#[effect(facet_typegen)]` calls
/// [`variant`](Self::variant) once per variant, in declaration order, then
/// [`finish`](Self::finish).
pub struct EffectBuilder<'a> {
    registry: &'a mut TypeRegistry,
    meta: EffectMeta,
    /// SPIKE: nested effects. The doc comment of each variant of the effect's
    /// FFI enum, by index. A nested variant has no operation type to take its
    /// doc from, so it takes the doc of the variant.
    variant_docs: Vec<Vec<String>>,
}

impl<'a> EffectBuilder<'a> {
    pub(super) const fn new(
        registry: &'a mut TypeRegistry,
        effect: QualifiedTypeName,
        variant_docs: Vec<Vec<String>>,
    ) -> Self {
        Self {
            registry,
            meta: EffectMeta {
                effect,
                variants: Vec::new(),
            },
            variant_docs,
        }
    }

    /// Record one variant, carrying operation `Op` under the Rust identifier
    /// `ident`.
    ///
    /// # Errors
    /// Returns a [`TypeGenError`] if `Op::Output` cannot be reflected.
    pub fn variant<'facet, Op>(mut self, ident: &str) -> Result<Self, TypeGenError>
    where
        Op: Operation + Facet<'facet>,
        Op::Output: Facet<'facet>,
    {
        let kind = Op::KIND;

        // A notification is never resolved, so its output type is irrelevant —
        // and it is `()`, which no shell wants to see in a signature.
        let output = if kind == Some(OperationKind::Notify) {
            None
        } else {
            Some(
                self.registry
                    .builder
                    .format_of::<Op::Output>()
                    .map_err(|e| {
                        TypeGenError::Generation(format!(
                            "couldn't reflect the output of operation {}: {e}",
                            std::any::type_name::<Op>()
                        ))
                    })?,
            )
        };

        self.meta.variants.push(EffectVariantMeta {
            index: self.meta.variants.len(),
            ident: ident.to_string(),
            kind,
            output,
            render: TypeId::of::<Op>() == TypeId::of::<crate::render::RenderOperation>(),
            doc: Doc::from(Op::SHAPE).comments().to_vec(),
            nested: None,
            group: None,
        });

        Ok(self)
    }

    /// SPIKE: nested effects. Record one variant that holds the child effect
    /// whose FFI enum is `ChildFfi`, under the Rust identifier `ident`.
    ///
    /// The variant carries the doc comment of the variant itself, because the
    /// FFI enum of the child has no doc comment.
    ///
    /// # Errors
    /// Returns a [`TypeGenError`] if `ChildFfi` is not a named type, or if it
    /// is in the namespace of this effect. A nested effect needs a namespace
    /// of its own, because the plugins emit the handler API once in each
    /// namespace.
    pub fn nested<'facet, ChildFfi>(mut self, ident: &str) -> Result<Self, TypeGenError>
    where
        ChildFfi: Facet<'facet>,
    {
        let format = self.registry.builder.format_of::<ChildFfi>().map_err(|e| {
            TypeGenError::Generation(format!(
                "couldn't reflect the nested effect {}: {e}",
                std::any::type_name::<ChildFfi>()
            ))
        })?;
        let Format::TypeName(name) = format else {
            return Err(TypeGenError::Generation(format!(
                "nested effect {} is not a named type",
                std::any::type_name::<ChildFfi>()
            )));
        };
        if name.namespace == self.meta.effect.namespace {
            return Err(TypeGenError::Generation(format!(
                "the nested effect `{}` in variant `{ident}` is in the namespace `{}` of its host `{}`. \
                 A nested effect needs its own namespace. Give it a different one with \
                 `#[effect(nested(namespace = \"...\"))]` on the variant. If the child effect \
                 has its own `fg::namespace` attribute, change that attribute too.",
                name.name, name.namespace, self.meta.effect.name
            )));
        }

        let index = self.meta.variants.len();
        let doc = self.variant_docs.get(index).cloned().unwrap_or_default();
        self.meta.variants.push(EffectVariantMeta {
            index,
            ident: ident.to_string(),
            kind: None,
            output: None,
            render: false,
            doc,
            nested: Some(name),
            group: None,
        });

        Ok(self)
    }

    /// Put the variant that was recorded last into the handler group `name`.
    ///
    /// `#[typegen(group = "Name")]` on a variant calls this method after
    /// [`variant`](Self::variant). Variants with the same `name` are in the
    /// same group. [`TypeRegistry::build`] checks the name.
    #[must_use]
    pub fn group(mut self, name: &str) -> Self {
        debug_assert!(
            !self.meta.variants.is_empty(),
            "`group` needs a variant, so call `variant` first"
        );
        if let Some(variant) = self.meta.variants.last_mut() {
            variant.group = Some(name.to_string());
        }
        self
    }

    /// Hand the recorded metadata back to the registry.
    pub fn finish(self) {
        let effect = self.meta.effect.clone();
        self.registry.effects.retain(|e| e.effect != effect);
        self.registry.effects.push(self.meta);
    }
}
