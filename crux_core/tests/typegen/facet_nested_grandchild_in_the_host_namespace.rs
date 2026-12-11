#![allow(clippy::unsafe_derive_deserialize)]

use crux_core::{
    Command, macros::effect, render::RenderOperation, type_generation::facet::TypeRegistry,
};
use facet::Facet;

mod profile {
    use crux_core::macros::effect;
    use crux_http::protocol::HttpRequest;

    /// In ROOT, which the attribute must say: with no namespace, the
    /// type would take the namespace of `Account`, which holds it.
    #[effect(facet_typegen)]
    #[facet(facet_generate_attrs::namespace)]
    pub enum ProfileEffect {
        Http(HttpRequest),
    }
}

mod account {
    use crux_core::macros::effect;

    use super::profile;

    #[effect(facet_typegen)]
    #[facet(facet_generate_attrs::namespace = "Account")]
    pub enum Effect {
        #[effect(nested)]
        Profile(profile::ProfileEffect),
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
        ViewModel
    }
}

#[test]
fn is_rejected() {
    let Err(error) = TypeRegistry::new()
        .register_app::<App>()
        .expect("each child is in a namespace other than its host's")
        .build()
    else {
        panic!("expected the registry to reject two effects in ROOT");
    };
    assert!(
        error
            .to_string()
            .contains("A nested effect needs its own namespace"),
        "unexpected error: {error}"
    );
}
