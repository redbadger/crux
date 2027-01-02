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
}

impl<'a> EffectBuilder<'a> {
    pub(super) const fn new(registry: &'a mut TypeRegistry, effect: QualifiedTypeName) -> Self {
        Self {
            registry,
            meta: EffectMeta {
                effect,
                variants: Vec::new(),
            },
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
            group: None,
        });

        Ok(self)
    }

    /// Put the variant that was recorded last into the handler group `name`.
    ///
    /// `#[typegen(group = "Name")]` on a variant calls this method after
    /// [`variant`](Self::variant). Variants with the same `name` are in the
    /// same group.
    ///
    /// [`TypeRegistry::build`] returns an error if `name` is not in upper camel
    /// case, or if the variant carries the render operation. The function that
    /// generates a language returns an error if `name` clashes with another name
    /// in that language. For example, `CodeGenerator::csharp` rejects a group with
    /// the name of a variant in no group.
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
