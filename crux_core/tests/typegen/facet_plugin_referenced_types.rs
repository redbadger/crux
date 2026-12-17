use std::fs;

use crux_core::{
    Command,
    macros::{Operation, effect},
    render::RenderOperation,
    type_generation::facet::{Config, TypeRegistry},
};
use facet::Facet;
use serde::{Deserialize, Serialize};

use super::toolchain::swift_build;

#[derive(Facet)]
#[repr(C)]
pub enum Event {
    None,
}

#[derive(Facet)]
#[facet(facet_generate_attrs::namespace = "ui")]
pub struct ViewModel {
    pub count: u32,
}

#[derive(Facet, Debug, Clone, Serialize, Deserialize)]
#[repr(C)]
#[facet(facet_generate_attrs::namespace = "kit")]
pub enum Presence {
    Present,
    Absent,
}

#[allow(clippy::unsafe_derive_deserialize)]
#[derive(Operation, Facet, Debug, Clone, Serialize, Deserialize)]
#[operation(request, output = Presence)]
pub struct Probe;

#[effect(facet_typegen)]
pub enum Effect {
    Render(RenderOperation),
    Probe(Probe),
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
        ViewModel { count: 0 }
    }
}

fn generator() -> crux_core::type_generation::facet::CodeGenerator {
    TypeRegistry::new()
        .register_app::<App>()
        .expect("should register the app")
        .build()
        .expect("should build the registry")
}

fn occurrences(source: &str, fragment: &str) -> usize {
    source.matches(fragment).count()
}

/// `typescript()` fails unless `tsc` accepts the package, so success is a
/// compile check.
#[test]
fn typescript_imports_namespaces_only_the_shell_api_names() {
    let dir = tempfile::tempdir().expect("should create a temp dir");
    generator()
        .typescript(&Config::builder("shared_types", dir.path()).build())
        .expect("tsc should type-check the generated package");

    let source = fs::read_to_string(dir.path().join("shared_types.ts"))
        .expect("should write a TypeScript module");

    assert!(source.contains("probe(operation: Probe): Promise<Kit.Presence>;"));
    assert_eq!(
        occurrences(&source, "import * as Kit from"),
        1,
        "expected `Kit` imported once:\n{source}"
    );
    assert_eq!(
        occurrences(&source, "import * as Ui from"),
        1,
        "expected `Ui` imported once:\n{source}"
    );
}

/// Swift has to import the namespace's module and declare the target
/// dependency on it, or the package does not build.
#[test]
fn swift_imports_namespaces_only_the_shell_api_names() {
    let dir = tempfile::tempdir().expect("should create a temp dir");
    generator()
        .swift(&Config::builder("App", dir.path()).build())
        .expect("swift type generation should succeed");

    let package = dir.path().join("App");
    let source = fs::read_to_string(package.join("Sources/App/App.swift"))
        .expect("should write a Swift module");
    let manifest =
        fs::read_to_string(package.join("Package.swift")).expect("should write a manifest");

    assert!(source.contains("func probe(_ operation: Probe) async -> Kit.Presence"));
    for module in ["Kit", "Ui"] {
        assert_eq!(
            occurrences(&source, &format!("import {module}\n")),
            1,
            "expected `{module}` imported once:\n{source}"
        );
    }

    let app_target = manifest
        .split(".target(")
        .skip(1)
        .find(|target| target.contains(r#"name: "App","#))
        .expect("should declare the app's target");
    for module in ["Kit", "Ui"] {
        assert!(
            app_target.contains(&format!(r#""{module}""#)),
            "expected the app's target to depend on `{module}`:\n{manifest}"
        );
    }

    swift_build(&package);
}
