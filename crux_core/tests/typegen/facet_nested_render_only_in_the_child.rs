#![allow(clippy::unsafe_derive_deserialize)]

use crux_core::{
    Command,
    macros::effect,
    type_generation::facet::{Config, TypeRegistry},
};
use crux_http::protocol::HttpRequest;
use facet::Facet;

use super::toolchain::swift_build;

mod account {
    use crux_core::{macros::effect, render::RenderOperation};

    #[effect(facet_typegen)]
    #[facet(facet_generate_attrs::namespace = "Account")]
    pub enum Effect {
        Render(RenderOperation),
    }
}

#[derive(Facet)]
#[repr(C)]
pub enum Event {
    Start,
}

#[derive(Facet)]
pub struct ViewModel {
    pub signed_in: bool,
}

#[effect(facet_typegen)]
pub enum Effect {
    Http(HttpRequest),
    #[effect(nested)]
    Account(account::Effect),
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
        ViewModel { signed_in: false }
    }
}

#[test]
fn core_is_generated_and_compiles() {
    let dir = tempfile::tempdir().expect("should create a temp dir");
    TypeRegistry::new()
        .register_app::<App>()
        .expect("should register the host app")
        .build()
        .expect("should build the registry")
        .swift(&Config::builder("App", dir.path()).build())
        .expect("swift type generation should succeed");

    let package = dir.path().join("App");
    let source = std::fs::read_to_string(package.join("Sources/App/App.swift"))
        .expect("should write a Swift module");
    assert!(
        source.contains("public final class Core {"),
        "expected a Core:\n{source}"
    );
    assert!(
        source.contains("if case .account(.render) = request.effect {"),
        "expected Core to handle the nested render:\n{source}"
    );
    swift_build(&package);
}
