// `#[derive(Facet)]` generates `unsafe` methods.
#![allow(clippy::unsafe_derive_deserialize)]

use crux_core::{
    Command,
    bridge::{BincodeFfiFormat, FfiFormat as _},
    macros::{Operation, effect},
    render::RenderOperation,
    type_generation::facet::{Config, TypeRegistry},
};
use facet::Facet;
use serde::{Deserialize, Serialize};

use super::toolchain::{build, kotlinc_build, swift_build};

#[derive(Facet)]
#[repr(C)]
pub enum Event {
    None,
}

#[derive(Facet)]
pub struct ViewModel;

#[derive(Operation, Facet, Debug, Clone, Serialize, Deserialize)]
#[operation(request, output = u32)]
pub struct Count;

#[effect(facet_typegen)]
pub enum Effect {
    Render(RenderOperation),
    // This operation does not exist.
    #[cfg(any())]
    Missing(missing::Operation),
    #[cfg(test)]
    Count(Count),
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

fn generator() -> crux_core::type_generation::facet::CodeGenerator {
    TypeRegistry::new()
        .register_app::<App>()
        .expect("should register the app")
        .build()
        .expect("should build the registry")
}

#[test]
fn the_generated_csharp_compiles() {
    let dir = tempfile::tempdir().expect("should create a temp dir");
    generator()
        .csharp(&Config::builder("Example.Shared", dir.path()).build())
        .expect("c# type generation should succeed");

    build(
        "dotnet",
        &["build", "--nologo"].map(std::ffi::OsStr::new),
        dir.path(),
    );
}

#[test]
fn the_generated_kotlin_compiles() {
    let dir = tempfile::tempdir().expect("should create a temp dir");
    generator()
        .kotlin(&Config::builder("com.example.shared", dir.path()).build())
        .expect("kotlin type generation should succeed");

    kotlinc_build(dir.path());
}

#[test]
fn the_generated_swift_compiles() {
    let dir = tempfile::tempdir().expect("should create a temp dir");
    generator()
        .swift(&Config::builder("App", dir.path()).build())
        .expect("swift type generation should succeed");

    swift_build(&dir.path().join("App"));
}

/// `typescript()` fails unless `tsc` accepts the module.
#[test]
fn the_generated_typescript_type_checks() {
    let dir = tempfile::tempdir().expect("should create a temp dir");
    generator()
        .typescript(&Config::builder("shared_types", dir.path()).build())
        .expect("tsc should type-check the generated module");
}

/// The generated Swift reads the index written by serde. The removed variant is
/// not counted in this index.
#[test]
fn a_removed_variant_is_not_counted_in_the_generated_index() {
    let dir = tempfile::tempdir().expect("should create a temp dir");
    generator()
        .swift(&Config::builder("App", dir.path()).build())
        .expect("swift type generation should succeed");

    let source = std::fs::read_to_string(dir.path().join("App/Sources/App/App.swift"))
        .expect("should read the generated Swift");
    assert!(!source.contains("missing"), "{source}");

    let mut bytes = vec![];
    BincodeFfiFormat::serialize(&mut bytes, &EffectFfi::Count(Count))
        .expect("should serialize the effect");
    assert_eq!(bytes[..4], 1_u32.to_le_bytes());

    let deserialize = source
        .split("enum Effect")
        .nth(1)
        .and_then(|effect| effect.split("func deserialize").nth(1))
        .expect("should find the deserializer of the effect");
    let count = deserialize
        .split("case 1:")
        .nth(1)
        .expect("should have a case 1");
    assert!(count.contains("return .count("), "{deserialize}");
    assert!(!deserialize.contains("case 2:\n"), "{deserialize}");
}
