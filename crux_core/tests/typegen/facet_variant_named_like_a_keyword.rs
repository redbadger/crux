// `#[derive(Facet)]` generates `unsafe` methods.
#![allow(clippy::unsafe_derive_deserialize)]

use crux_core::{
    Command,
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

#[derive(Operation, Facet, Debug, Clone, Serialize, Deserialize)]
#[operation(stream, output = u32)]
pub struct Watch;

#[derive(Operation, Facet, Debug, Clone, Serialize, Deserialize)]
#[operation(notify)]
pub struct Measure;

#[effect(facet_typegen)]
pub enum Effect {
    Render(RenderOperation),
    Class(Count),
    When(Watch),
    Is(Measure),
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
#[ignore = "the C# dispatcher uses `when` as a variable name in a `case`"]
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
#[ignore = "the Kotlin handler API does not escape a method name that is a keyword"]
fn the_generated_kotlin_compiles() {
    let dir = tempfile::tempdir().expect("should create a temp dir");
    generator()
        .kotlin(&Config::builder("com.crux.example", dir.path()).build())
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
