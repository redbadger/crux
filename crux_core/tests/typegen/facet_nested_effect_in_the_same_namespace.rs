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

/// The host's effect is in the namespace `App`, and the variant gives the
/// child the same namespace.
#[effect(facet_typegen)]
#[facet(facet_generate_attrs::namespace = "App")]
pub enum Effect {
    Render(RenderOperation),
    #[effect(nested(namespace = "App"))]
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

/// The registry rejects the second `Effect` in `App`, so a nested effect
/// needs a namespace of its own.
#[test]
fn is_rejected() {
    let mut registry = TypeRegistry::new();
    let Err(error) = registry.register_app::<App>() else {
        panic!("expected the registry to reject two `Effect` enums in `App`");
    };
    assert!(
        error
            .to_string()
            .contains(r#"two types generate as "Effect" in namespace "App""#),
        "unexpected error: {error}"
    );
}

/// A host with two nested variants that give their children one namespace.
/// The child effects have different names, so the registry accepts them, but
/// the handler API of one of them would be missing.
mod two_children {
    use crux_core::{Command, macros::effect, render::RenderOperation};

    use super::{Event, ViewModel};

    pub mod first {
        use crux_core::macros::effect;
        use crux_http::protocol::HttpRequest;

        #[effect(facet_typegen)]
        pub enum FirstEffect {
            Http(HttpRequest),
        }
    }

    pub mod second {
        use crux_core::macros::effect;
        use crux_http::protocol::HttpRequest;

        #[effect(facet_typegen)]
        pub enum SecondEffect {
            Http(HttpRequest),
        }
    }

    #[effect(facet_typegen)]
    pub enum Effect {
        Render(RenderOperation),
        #[effect(nested)]
        Shared(first::FirstEffect),
        #[effect(nested(namespace = "Shared"))]
        Other(second::SecondEffect),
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
}

/// Two nested variants that give their children one namespace are an error.
#[test]
fn two_children_in_one_namespace_are_rejected() {
    let Err(error) = TypeRegistry::new()
        .register_app::<two_children::App>()
        .expect("each child is in a namespace other than its host's")
        .build()
    else {
        panic!("expected the registry to reject two effects in `Shared`");
    };
    assert!(
        error.to_string().contains(
            "the effects `FirstEffect` and `SecondEffect` are both in the namespace `Shared`"
        ),
        "unexpected error: {error}"
    );
}
