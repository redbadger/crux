use crux_core::{
    Command,
    macros::effect,
    render::RenderOperation,
    type_generation::facet::{TypeGenError, TypeRegistry},
};
use facet::Facet;

// `#[derive(Facet)]` generates `unsafe` methods.
#[allow(clippy::unsafe_derive_deserialize)]
pub mod first {
    use facet::Facet;
    use serde::{Deserialize, Serialize};

    #[derive(Facet, Debug, Clone, Serialize, Deserialize)]
    pub struct Row {
        pub key: String,
    }
}

#[allow(clippy::unsafe_derive_deserialize)]
pub mod second {
    use facet::Facet;
    use serde::{Deserialize, Serialize};

    #[derive(Facet, Debug, Clone, Serialize, Deserialize)]
    pub struct Row {
        pub value: String,
    }
}

/// The event refers to two different types that are both called `Row`.
#[allow(dead_code)]
#[derive(Facet)]
#[repr(C)]
pub enum Event {
    First(first::Row),
    Second(second::Row),
}

#[derive(Facet)]
pub struct ViewModel;

#[effect(facet_typegen)]
pub enum Effect {
    Render(RenderOperation),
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

/// An error from `register_app` names the failure once. The text has one
/// `type generation failed:` prefix and doesn't end with a type name.
#[test]
fn a_registration_error_has_one_prefix_and_no_trailing_type_name() {
    let error = TypeRegistry::new()
        .register_app::<App>()
        .err()
        .expect("should reject two types with the same name");

    assert!(matches!(error, TypeGenError::Generation(_)));
    assert_eq!(
        error.to_string(),
        "type generation failed: couldn't register type \
         typegen::facet_register_error::Event: two types generate as \"Row\" in namespace \
         \"ROOT\": `typegen::facet_register_error::first::Row` and \
         `typegen::facet_register_error::second::Row`. Rename one with \
         `#[facet(rename = \"...\")]` or give it its own namespace with \
         `#[facet(fg::namespace = \"...\")]`"
    );
}

/// The two types with the same name come from the output of an operation.
/// The error starts in `Operation::register_types_facet`, passes through the
/// code that `#[effect(facet_typegen)]` generates, and ends in `register_app`.
mod operation {
    // `#[derive(Facet)]` generates `unsafe` methods.
    #![allow(clippy::unsafe_derive_deserialize)]

    use crux_core::{
        Command,
        type_generation::facet::{TypeGenError, TypeRegistry},
    };
    use facet::Facet;
    use serde::{Deserialize, Serialize};

    use super::{first, second};

    #[derive(Facet, Debug, Clone, Serialize, Deserialize)]
    pub struct Lookup;

    #[derive(Facet, Debug, Clone, Serialize, Deserialize)]
    pub struct Reply {
        pub first: first::Row,
        pub second: second::Row,
    }

    impl crux_core::capability::Operation for Lookup {
        type Output = Reply;
    }

    #[derive(Facet)]
    #[repr(C)]
    pub enum Event {
        None,
    }

    #[derive(Facet)]
    pub struct ViewModel;

    #[crux_core::macros::effect(facet_typegen)]
    pub enum Effect {
        Lookup(Lookup),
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

    /// An error that starts in an operation has one `type generation failed:`
    /// prefix and doesn't end with a type name.
    #[test]
    fn an_operation_registration_error_has_one_prefix_and_no_trailing_type_name() {
        let error = TypeRegistry::new()
            .register_app::<App>()
            .err()
            .expect("should reject two types with the same name");

        assert!(matches!(error, TypeGenError::Generation(_)));
        assert_eq!(
            error.to_string(),
            "type generation failed: couldn't register type \
             typegen::facet_register_error::operation::Reply: two types generate as \"Row\" in \
             namespace \"ROOT\": `typegen::facet_register_error::first::Row` and \
             `typegen::facet_register_error::second::Row`. Rename one with \
             `#[facet(rename = \"...\")]` or give it its own namespace with \
             `#[facet(fg::namespace = \"...\")]`"
        );
    }
}
