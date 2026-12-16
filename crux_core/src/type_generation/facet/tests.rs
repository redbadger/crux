//! Checks of the names that [`TypeRegistry::build`] rejects.
//!
//! The generated `OperationKind` type and accessor are in every shell, so an
//! effect variant cannot take the name, in any spelling that a language emits.
//! `#[effect(facet_typegen)]` cannot make these effects, because two of their
//! variants carry one operation. The tests record each effect by hand.

use facet::Facet;

use super::{TypeGenError, TypeRegistry};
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
