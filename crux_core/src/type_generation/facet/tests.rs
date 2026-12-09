//! Checks of the names that [`TypeRegistry::build`] rejects.
//!
//! The generated `OperationKind` type and accessor are in every shell, so an
//! effect variant cannot take the name, in any spelling that a language emits.
//! `#[effect(facet_typegen)]` cannot make these effects, because two of their
//! variants carry one operation. The tests record each effect by hand.
//!
//! The checks of handler groups are here too (see [`validate_groups`]).

use facet::Facet;
use facet_generate::{Registry, reflection::format::QualifiedTypeName};

use super::{EffectMeta, EffectVariantMeta, TypeGenError, TypeRegistry, validate_groups};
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

fn message_for<'a, E: Facet<'a>>(second: &str) -> Option<String> {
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

    match registry.build() {
        Ok(_) => None,
        Err(TypeGenError::Generation(message)) => Some(message),
        Err(other) => panic!("unexpected error: {other}"),
    }
}

#[test]
fn a_variant_cannot_be_called_operation_kind() {
    let message = message_for::<Plain>("OperationKind").expect("should reject the variant");
    assert!(
        message.contains("variant `OperationKind` of effect `Plain`"),
        "unexpected message: {message}"
    );
}

/// The C# emitter spells `operation_kind` as the record `OperationKind`,
/// and the Swift emitter spells it as the case `operationKind`.
#[test]
fn a_snake_case_variant_collides_with_the_generated_names() {
    let message = message_for::<SnakeCase>("operation_kind").expect("should reject the variant");
    assert!(
        message.contains("variant `operation_kind` of effect `SnakeCase`"),
        "unexpected message: {message}"
    );
    assert!(
        message.contains("C# record of the variant is called `OperationKind`"),
        "unexpected message: {message}"
    );
}

/// The Rust identifier is fine here. The registry name is the one that
/// each language respells.
#[test]
fn a_renamed_variant_collides_with_the_generated_names() {
    let message = message_for::<Renamed>("Kind").expect("should reject the variant");
    assert!(
        message.contains("variant `Kind` of effect `Renamed`"),
        "unexpected message: {message}"
    );
    assert!(
        message.contains("C# record of the variant is called `OperationKind`"),
        "unexpected message: {message}"
    );
}

#[test]
fn a_variant_with_another_name_is_accepted() {
    assert_eq!(message_for::<Fine>("Kind"), None);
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
            nested: None,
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
        let Err(TypeGenError::Generation(message)) =
            validate_groups(&Registry::new(), &[effect_in_group(group)])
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

    validate_groups(&Registry::new(), &[effect_in_group("Http")])
        .expect("`Http` is in upper camel case");
}

/// An effect with the variants `Get` in the group `group` and `Probe` in
/// no group.
fn effect_with_ungrouped_probe(group: &str) -> EffectMeta {
    let mut effect = effect_in_group(group);
    effect.variants.push(EffectVariantMeta {
        index: 1,
        ident: "Probe".to_string(),
        nested: None,
        group: None,
        ..effect.variants[0].clone()
    });
    effect
}

/// In C#, the property of the group `Probe` and the method of the
/// variant `Probe` would have the same name.
#[test]
fn a_group_cannot_have_the_name_of_a_variant_in_no_group() {
    let Err(TypeGenError::Generation(message)) =
        validate_groups(&Registry::new(), &[effect_with_ungrouped_probe("Probe")])
    else {
        panic!("expected a generation error for the group `Probe`");
    };
    assert_eq!(
        message,
        "effect group `Probe` has the same name as the variant `Probe`, which is in no group. In C#, the property of the group and the method of the variant would have the same name. Choose a different group name."
    );
}

/// `IGroupedEffectHandler` implements the methods of a group, so a group
/// can have the name of one of its own variants.
#[test]
fn a_group_can_have_the_name_of_its_own_variant() {
    validate_groups(&Registry::new(), &[effect_with_ungrouped_probe("Get")])
        .expect("the group `Get` can contain the variant `Get`");
}

/// An effect in the namespace `Feature`, with one variant in the group
/// `Store`.
fn namespaced_effect_in_store() -> EffectMeta {
    EffectMeta {
        effect: QualifiedTypeName::namespaced("Feature".to_string(), "Effect".to_string()),
        ..effect_in_group("Store")
    }
}

/// A registry with one unit struct called `name`.
fn registry_with(name: QualifiedTypeName) -> Registry {
    use facet_generate::reflection::format::{ContainerFormat, Doc};

    Registry::from([(name, ContainerFormat::UnitStruct(Doc::new()))])
}

/// The group handlers are written next to the effect enum, so a type in
/// the namespace of the effect clashes with them.
#[test]
fn a_group_handler_clashes_with_a_type_in_the_namespace_of_the_effect() {
    let registry = registry_with(QualifiedTypeName::namespaced(
        "Feature".to_string(),
        "StoreHandler".to_string(),
    ));

    let Err(TypeGenError::Generation(message)) =
        validate_groups(&registry, &[namespaced_effect_in_store()])
    else {
        panic!("expected a generation error for `StoreHandler`");
    };
    assert_eq!(
        message,
        "effect group `Store` would generate `StoreHandler`, but a shared type has that name. Choose a different group name, or rename the type with `#[facet(rename = \"...\")]`."
    );
}

/// A type in another namespace is in another module of the generated
/// code, so it does not clash with the group handlers.
#[test]
fn a_group_handler_does_not_clash_with_a_type_in_another_namespace() {
    let registry = registry_with(QualifiedTypeName::root("StoreHandler".to_string()));

    validate_groups(&registry, &[namespaced_effect_in_store()])
        .expect("a root `StoreHandler` does not clash with `Feature.StoreHandler`");
}
