use std::fs;

use crux_core::{
    Command,
    macros::{Operation, effect},
    type_generation::facet::{BoltFfi, Config, TypeGenError, TypeRegistry},
};
use facet::Facet;
use serde::{Deserialize, Serialize};

#[derive(Facet)]
#[repr(C)]
pub enum Event {
    None,
}

#[derive(Facet)]
pub struct ViewModel;

#[allow(clippy::unsafe_derive_deserialize)]
#[derive(Operation, Facet, Debug, Clone, Serialize, Deserialize)]
#[operation(request, output = Vec<u8>)]
pub struct Get {
    pub key: String,
}

#[effect(facet_typegen)]
pub enum Effect {
    Get(Get),
}

#[derive(Default)]
pub struct App;

impl crux_core::App for App {
    type Event = Event;
    type Model = ();
    type ViewModel = ViewModel;
    type Effect = Effect;

    fn update(&self, _event: Event, _model: &mut Self::Model) -> Command<Effect, Event> {
        Command::done()
    }

    fn view(&self, _model: &Self::Model) -> Self::ViewModel {
        ViewModel
    }
}

#[test]
fn no_core_is_generated_without_a_render_variant() {
    let dir = tempfile::tempdir().expect("should create a temp dir");
    TypeRegistry::new()
        .register_app::<App>()
        .expect("should register the app")
        .build()
        .expect("should build the registry")
        .swift(&Config::builder("App", dir.path()).build())
        .expect("swift type generation should succeed");

    let source = fs::read_to_string(dir.path().join("App/Sources/App/App.swift"))
        .expect("should write a Swift module");

    assert!(source.contains("public protocol EffectHandler: Sendable {"));
    assert!(!source.contains("CoreBridge"));
    assert!(!source.contains("public final class Core {"));
    // `Observation` is imported only for `Core`.
    assert!(!source.contains("import Observation"));
}

/// …so there is nothing for a bridge to be the bridge of.
#[test]
fn boltffi_needs_a_render_variant() {
    let dir = tempfile::tempdir().expect("should create a temp dir");
    let error = TypeRegistry::new()
        .register_app::<App>()
        .expect("should register the app")
        .build()
        .expect("should build the registry")
        .boltffi(BoltFfi::new().swift("Shared"))
        .swift(&Config::builder("App", dir.path()).build())
        .expect_err("should reject the configuration");

    let TypeGenError::Generation(message) = error else {
        panic!("expected a generation error");
    };
    assert!(
        message.contains("`boltffi`"),
        "unexpected message: {message}"
    );
    assert!(
        message.contains("render variant"),
        "unexpected message: {message}"
    );
}
