#![allow(clippy::unsafe_derive_deserialize)]

use crux_core::{
    Command, macros::effect, render::RenderOperation, type_generation::facet::TypeRegistry,
};
use facet::Facet;

mod profile {
    use crux_core::macros::effect;
    use crux_http::protocol::HttpRequest;

    #[effect(facet_typegen)]
    pub enum ProfileEffect {
        Http(HttpRequest),
    }
}

/// The child. Its variant gives the grandchild the namespace `App`, which is
/// also the namespace of the host.
mod account {
    use crux_core::macros::effect;

    use super::profile;

    #[effect(facet_typegen)]
    pub enum Effect {
        #[effect(nested(namespace = "App"))]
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

/// The host's effect is in the namespace `App`.
#[effect(facet_typegen)]
#[facet(facet_generate_attrs::namespace = "App")]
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

/// Each child is in a namespace other than its direct host's, so
/// registration succeeds. The check in `build` finds the grandchild in the
/// namespace of the host.
#[test]
fn is_rejected() {
    let Err(error) = TypeRegistry::new()
        .register_app::<App>()
        .expect("each child is in a namespace other than its host's")
        .build()
    else {
        panic!("expected the registry to reject two effects in `App`");
    };
    assert!(
        error
            .to_string()
            .contains("the effects `Effect` and `ProfileEffect` are both in the namespace `App`"),
        "unexpected error: {error}"
    );
}

/// A grandchild with its own `#[facet(fg::namespace)]`, which puts it in
/// ROOT.
mod root_profile {
    use crux_core::macros::effect;
    use crux_http::protocol::HttpRequest;

    #[effect(facet_typegen)]
    #[facet(facet_generate_attrs::namespace)]
    pub enum ProfileEffect {
        Http(HttpRequest),
    }

    /// The child, which gives the grandchild the namespace `Profile`.
    pub mod account {
        use crux_core::macros::effect;

        #[effect(facet_typegen)]
        pub enum Effect {
            #[effect(nested)]
            Profile(super::ProfileEffect),
        }
    }

    /// The host, in ROOT.
    pub mod host {
        use crux_core::{Command, macros::effect, render::RenderOperation};

        use super::super::{Event, ViewModel};

        #[effect(facet_typegen)]
        pub enum Effect {
            Render(RenderOperation),
            #[effect(nested)]
            Account(super::account::Effect),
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
}

/// A grandchild whose own attribute puts it in ROOT, where the host is, can't
/// take the namespace that its variant gives. The pin rejects it before the
/// check in `build` can run.
#[test]
fn a_grandchild_in_root_by_its_own_attribute_is_rejected() {
    let Err(error) = TypeRegistry::new().register_app::<root_profile::host::App>() else {
        panic!("expected the registry to reject `ProfileEffect` in `Profile`");
    };
    assert!(
        error.to_string().contains(
            "`typegen::facet_nested_grandchild_in_the_host_namespace::root_profile::ProfileEffect` \
             has its own `#[facet(fg::namespace)]`, which puts it in ROOT, \
             but the host puts it in the namespace `Profile`. \
             Remove the `fg::namespace` attribute from the type. Cause: "
        ),
        "unexpected error: {error}"
    );
}
