//! Checks of the names of effect variants and handler groups.
//!
//! In C#, the effect record has an `OperationKind` property, so the record of a
//! variant cannot have that name. `#[effect(facet_typegen)]` cannot make the
//! effects of these tests, because two of their variants carry one operation.
//! The tests record each effect by hand.
//!
//! The checks of handler groups in [`TypeRegistry::build`] are here too (see
//! [`validate_groups`]).

use facet::Facet;
use facet_generate::reflection::format::QualifiedTypeName;

use super::{
    CodeGenerator, Config, EffectMeta, EffectVariantMeta, TypeGenError, TypeRegistry,
    validate_groups,
};
use crate::render::RenderOperation;

#[derive(Facet)]
#[repr(C)]
pub enum Plain {
    Render(RenderOperation),
    OperationKind(RenderOperation),
}

#[derive(Facet)]
#[repr(C)]
#[allow(non_camel_case_types)]
pub enum SnakeCase {
    Render(RenderOperation),
    operation_kind(RenderOperation),
}

#[derive(Facet)]
#[repr(C)]
pub enum Renamed {
    Render(RenderOperation),
    #[facet(rename = "operation_kind")]
    Kind(RenderOperation),
}

#[derive(Facet)]
#[repr(C)]
pub enum Fine {
    Render(RenderOperation),
    #[facet(rename = "operation_type")]
    Kind(RenderOperation),
}

/// The generator for the effect `E`, whose second variant has the Rust
/// identifier `second`.
fn generator_for<'a, E: Facet<'a>>(second: &str) -> CodeGenerator {
    let mut registry = TypeRegistry::new();
    registry
        .register_type::<E>()
        .expect("should register the effect");
    registry
        .register_root_effect::<E>()
        .expect("should start recording the effect")
        .variant::<RenderOperation>("Render")
        .expect("Render")
        .variant::<RenderOperation>(second)
        .expect("second variant")
        .finish();
    registry.build().expect("should build the registry")
}

/// Returns the message of the error that `generate` gives, or `None` if it
/// succeeds.
fn rejection(generate: impl FnOnce(&Config) -> Result<(), TypeGenError>) -> Option<String> {
    let dir = tempfile::tempdir().expect("should create a temp dir");
    match generate(&Config::builder("Shared", dir.path()).build()) {
        Ok(()) => None,
        Err(TypeGenError::Generation(message)) => Some(message),
        Err(other) => panic!("unexpected error: {other}"),
    }
}

/// Checks that C# rejects the variant `variant` of the effect `effect`, and
/// that Swift and Kotlin accept it.
///
/// TypeScript rejects it too, but facet-generate makes that check: the
/// constructor function of the variant has the name of the accessor.
#[track_caller]
fn assert_only_csharp_has_a_rule(generator: &CodeGenerator, effect: &str, variant: &str) {
    assert_eq!(
        rejection(|config| generator.csharp(config)).as_deref(),
        Some(
            format!(
                "C#: variant `{variant}` of effect `{effect}` generates the record `OperationKind`, but the effect record has a generated property with that name. Rename the variant with `#[facet(rename = \"...\")]`."
            )
            .as_str()
        )
    );
    assert_eq!(rejection(|config| generator.swift(config)), None);
    assert_eq!(rejection(|config| generator.kotlin(config)), None);

    let message = rejection(|config| generator.typescript(config))
        .expect("TypeScript should reject the variant");
    let accessor = format!("{}OperationKind", super::plugins::lower_camel(effect));
    assert!(
        message.contains(&format!("`{accessor}`")) && message.contains(variant),
        "unexpected message: {message}"
    );
}

#[test]
fn a_csharp_variant_cannot_be_called_operation_kind() {
    assert_only_csharp_has_a_rule(
        &generator_for::<Plain>("OperationKind"),
        "Plain",
        "OperationKind",
    );
}

/// The C# emitter spells `operation_kind` as the record `OperationKind`.
#[test]
fn a_csharp_variant_cannot_be_called_operation_kind_in_snake_case() {
    assert_only_csharp_has_a_rule(
        &generator_for::<SnakeCase>("operation_kind"),
        "SnakeCase",
        "operation_kind",
    );
}

/// The Rust identifier is fine here. The record takes its name from the
/// registry name.
#[test]
fn a_csharp_variant_cannot_be_renamed_to_operation_kind() {
    assert_only_csharp_has_a_rule(
        &generator_for::<Renamed>("Kind"),
        "Renamed",
        "operation_kind",
    );
}

/// The `OperationKind` property is generated without the handler API too.
#[test]
fn a_csharp_variant_cannot_be_called_operation_kind_without_effect_handlers() {
    assert_only_csharp_has_a_rule(
        &generator_for::<Plain>("OperationKind").without_effect_handlers(),
        "Plain",
        "OperationKind",
    );
}

#[test]
fn a_variant_with_another_name_is_accepted() {
    let generator = generator_for::<Fine>("Kind");
    assert_eq!(rejection(|config| generator.csharp(config)), None);
    assert_eq!(rejection(|config| generator.typescript(config)), None);
}

/// An effect with one variant in the group `group`.
fn effect_in_group(group: &str) -> EffectMeta {
    EffectMeta {
        effect: QualifiedTypeName::root("Effect".to_string()),
        variants: vec![EffectVariantMeta {
            index: 0,
            ident: "Get".to_string(),
            kind: None,
            output: None,
            render: false,
            doc: Vec::new(),
            group: Some(group.to_string()),
        }],
    }
}

/// The macro rejects these names first. The check here is for a call to
/// `EffectBuilder::group` that does not come from the macro.
#[test]
fn a_group_name_must_be_upper_camel_case() {
    for (group, suggestion) in [
        ("HTTP", "use `Http`."),
        ("key_value", "use `KeyValue`."),
        ("", "use a name such as `Store`."),
    ] {
        let Err(TypeGenError::Generation(message)) = validate_groups(&effect_in_group(group))
        else {
            panic!("expected a generation error for `{group}`");
        };
        assert_eq!(
            message,
            format!(
                "effect group `{group}` is not in upper camel case. A group name becomes part of a type name in the shell (`<Name>Handler`), so {suggestion}"
            )
        );
    }

    validate_groups(&effect_in_group("Http")).expect("`Http` is in upper camel case");
}
