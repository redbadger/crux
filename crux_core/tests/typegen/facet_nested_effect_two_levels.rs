#![allow(clippy::unsafe_derive_deserialize)]

use crux_core::{
    Command,
    macros::effect,
    render::RenderOperation,
    type_generation::facet::{Config, TypeRegistry},
};
use facet::Facet;

use super::toolchain::swift_build;

mod profile {
    use crux_core::{macros::effect, render::RenderOperation};
    use crux_http::protocol::HttpRequest;

    #[effect(facet_typegen)]
    #[facet(facet_generate_attrs::namespace = "Profile")]
    pub enum Effect {
        Http(HttpRequest),
        Render(RenderOperation),
    }
}

mod account {
    use crux_core::{macros::effect, render::RenderOperation};

    use super::profile;

    #[effect(facet_typegen)]
    #[facet(facet_generate_attrs::namespace = "Account")]
    pub enum Effect {
        Render(RenderOperation),
        #[effect(nested)]
        Profile(profile::Effect),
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
    Render(RenderOperation),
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
fn core_handles_both_nested_renders_and_compiles() {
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
        source.contains("case .render, .account(.render), .account(.profile(.render)):"),
        "expected Core to handle both nested renders:\n{source}"
    );
    swift_build(&package);
}
