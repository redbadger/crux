#![allow(clippy::unsafe_derive_deserialize)]

use crux_core::{
    Command, macros::effect, render::RenderOperation, type_generation::facet::TypeRegistry,
};
use facet::Facet;

mod child {
    use crux_core::macros::effect;
    use crux_http::protocol::HttpRequest;

    #[effect(facet_typegen)]
    pub enum Effect {
        Http(HttpRequest),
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
    #[effect(nested)]
    Child(child::Effect),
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

/// The registry rejects the second `Effect` in ROOT, so a nested effect
/// needs a namespace of its own.
#[test]
fn is_rejected() {
    let mut registry = TypeRegistry::new();
    let Err(error) = registry.register_app::<App>() else {
        panic!("expected the registry to reject two `Effect` enums in ROOT");
    };
    assert!(
        error
            .to_string()
            .contains(r#"two types generate as "Effect" in namespace "ROOT""#),
        "unexpected error: {error}"
    );
}
