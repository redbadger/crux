// `#[derive(Facet)]` generates `unsafe` methods.
#![allow(clippy::unsafe_derive_deserialize)]

use crux_core::{
    Command,
    capability::Operation,
    macros::effect,
    render::RenderOperation,
    type_generation::facet::{Config, TypeGenError, TypeRegistry},
};
use crux_http::protocol::HttpRequest;
use facet::Facet;

use super::toolchain::{build, kotlinc_build, swift_build};

/// The types of a feature, each in the `Feature` namespace.
mod feature {
    #![allow(clippy::unsafe_derive_deserialize)]

    use crux_core::{macros::effect, render::RenderOperation};
    use crux_http::protocol::HttpRequest;
    use facet::Facet;

    #[derive(Facet)]
    #[repr(C)]
    #[facet(facet_generate_attrs::namespace = "Feature")]
    pub enum Event {
        Refresh,
    }

    #[derive(Facet)]
    #[facet(facet_generate_attrs::namespace = "Feature")]
    pub struct ViewModel {
        pub text: String,
    }

    #[effect(facet_typegen)]
    #[facet(facet_generate_attrs::namespace = "Feature")]
    pub enum Effect {
        Render(RenderOperation),
        Http(HttpRequest),
    }
}

#[derive(Facet)]
#[repr(C)]
pub enum Event {
    Start,
}

#[derive(Facet)]
pub struct ViewModel {
    pub count: u32,
}

#[effect(facet_typegen)]
pub enum Effect {
    Render(RenderOperation),
    Http(HttpRequest),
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

/// Registers the `Feature` effect, its operations and their outputs, and
/// the `Event` and `ViewModel` of the feature.
fn register_feature(registry: &mut TypeRegistry) -> Result<&mut TypeRegistry, TypeGenError> {
    let registry = registry.register_in_namespace_of::<feature::EffectFfi>(|registry| {
        let registry = RenderOperation::register_types_facet(registry)?;
        HttpRequest::register_types_facet(registry)
    })?;
    registry
        .register_type::<feature::EffectFfi>()?
        .register_type::<feature::Event>()?
        .register_type::<feature::ViewModel>()
}

fn generator() -> crux_core::type_generation::facet::CodeGenerator {
    let mut registry = TypeRegistry::new();
    registry
        .register_app::<App>()
        .expect("should register the root app");
    register_feature(&mut registry).expect("should register the feature effect");
    registry.build().expect("should build the registry")
}

#[test]
fn the_generated_swift_compiles() {
    let dir = tempfile::tempdir().expect("should create a temp dir");
    generator()
        .swift(&Config::builder("App", dir.path()).build())
        .expect("swift type generation should succeed");

    let package = dir.path().join("App");
    for module in ["App", "Feature"] {
        let path = package.join(format!("Sources/{module}/{module}.swift"));
        let source = std::fs::read_to_string(&path)
            .unwrap_or_else(|e| panic!("should read {}: {e}", path.display()));
        for import in ["import CruxCore\n", "import CruxHttp\n"] {
            assert!(
                source.contains(import),
                "expected `{import}` in the module `{module}`:\n{source}"
            );
        }
    }

    swift_build(&package);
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

/// `typescript()` fails unless `tsc` accepts the package.
#[test]
fn the_generated_typescript_type_checks() {
    let dir = tempfile::tempdir().expect("should create a temp dir");
    generator()
        .typescript(&Config::builder("shared_types", dir.path()).build())
        .expect("tsc should type-check the generated package");
}

/// A custom operation with no namespace of its own goes into the
/// namespace of the effect that carries it. If effects in two namespaces
/// carry it, it has no single home, so type generation rejects it rather
/// than duplicate it.
mod custom_operation_without_a_namespace {
    #![allow(clippy::unsafe_derive_deserialize)]

    use crux_core::{
        Command,
        capability::Operation,
        macros::{Operation, effect},
        render::RenderOperation,
        type_generation::facet::{TypeGenError, TypeRegistry},
    };
    use facet::Facet;
    use serde::{Deserialize, Serialize};

    #[derive(Operation, Facet, Debug, Clone, Serialize, Deserialize)]
    #[operation(request, output = Pong)]
    pub struct Ping;

    #[derive(Facet, Debug, Clone, Serialize, Deserialize)]
    pub struct Pong {
        pub value: u32,
    }

    mod feature {
        #![allow(clippy::unsafe_derive_deserialize)]

        use crux_core::macros::effect;

        use super::Ping;

        #[effect(facet_typegen)]
        #[facet(facet_generate_attrs::namespace = "Feature")]
        pub enum Effect {
            Ping(Ping),
        }
    }

    #[derive(Facet)]
    #[repr(C)]
    pub enum Event {
        Start,
    }

    #[derive(Facet)]
    pub struct ViewModel;

    #[effect(facet_typegen)]
    pub enum Effect {
        Render(RenderOperation),
        Ping(Ping),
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
    fn effects_in_two_namespaces_cannot_carry_it() {
        let mut registry = TypeRegistry::new();
        registry
            .register_app::<App>()
            .expect("should register the root app");
        let error = registry
            .register_in_namespace_of::<feature::EffectFfi>(Ping::register_types_facet)
            .err()
            .expect("should reject the operation in a second namespace");

        let TypeGenError::Generation(message) = error else {
            panic!("expected a generation error");
        };
        assert!(
            message.contains(r#"generates as "Ping" in two namespaces, "ROOT" and "Feature""#),
            "unexpected message: {message}"
        );
        // An app with no nested effect gets the general hint, with no word
        // about a nested app.
        assert!(
            message.contains(
                r#"is in two namespaces, `ROOT` and `Feature`, because types in both refer to it. Give it a namespace of its own with `#[facet(fg::namespace = "...")]`. Cause: "#
            ),
            "unexpected message: {message}"
        );
    }
}
