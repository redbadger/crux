use crux_core::{
    Command,
    macros::effect,
    render::RenderOperation,
    type_generation::facet::{TypeGenError, TypeRegistry},
};
use facet::Facet;

#[derive(Facet)]
#[repr(C)]
pub enum Event {
    None,
}

#[derive(Facet)]
pub struct ViewModel;

#[allow(clippy::unsafe_derive_deserialize)]
#[derive(Facet)]
pub struct OperationKind {
    pub whoops: String,
}

#[allow(clippy::unsafe_derive_deserialize)]
#[derive(Facet)]
pub struct Core {
    pub whoops: String,
}

#[allow(clippy::unsafe_derive_deserialize)]
#[derive(Facet)]
pub struct FfiBridge {
    pub whoops: String,
}

#[allow(clippy::unsafe_derive_deserialize)]
#[derive(Facet)]
pub struct EffectDispatcherExtensions {
    pub whoops: String,
}

#[allow(clippy::unsafe_derive_deserialize)]
#[derive(Facet)]
pub struct EffectHandler {
    pub ok: String,
}

/// Two modules, each with a type whose name generates the same way.
pub mod first {
    use facet::Facet;

    #[allow(clippy::unsafe_derive_deserialize)]
    #[derive(Facet)]
    pub struct Delete {
        pub key: String,
    }
}

pub mod second {
    use facet::Facet;

    #[allow(clippy::unsafe_derive_deserialize)]
    #[derive(Facet)]
    pub struct Delete {
        pub value: String,
    }
}

/// Reaches `second::Delete` through a field rather than registering it.
#[allow(clippy::unsafe_derive_deserialize)]
#[derive(Facet)]
pub struct Holder {
    pub inner: second::Delete,
}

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

#[test]
fn a_type_cannot_be_called_operation_kind() {
    let error = TypeRegistry::new()
        .register_app::<App>()
        .expect("should register the app")
        .register_type::<OperationKind>()
        .expect("should register the clashing type")
        .build()
        .err()
        .expect("should reject the clashing type");

    let TypeGenError::Generation(message) = error else {
        panic!("expected a generation error");
    };
    assert!(
        message.contains("`OperationKind` is generated for the shell API"),
        "unexpected message: {message}"
    );
}

#[test]
fn a_type_cannot_be_called_core() {
    let error = TypeRegistry::new()
        .register_app::<App>()
        .expect("should register the app")
        .register_type::<Core>()
        .expect("should register the clashing type")
        .build()
        .err()
        .expect("should reject the clashing type");

    let TypeGenError::Generation(message) = error else {
        panic!("expected a generation error");
    };
    assert!(
        message.contains("`Core` is generated for the shell API"),
        "unexpected message: {message}"
    );
}

/// `FfiBridge` is reserved whether or not `boltffi` is configured: whether
/// a shared type clashes should not depend on how the shell is wired up.
#[test]
fn a_type_cannot_be_called_ffi_bridge() {
    let error = TypeRegistry::new()
        .register_app::<App>()
        .expect("should register the app")
        .register_type::<FfiBridge>()
        .expect("should register the clashing type")
        .build()
        .err()
        .expect("should reject the clashing type");

    let TypeGenError::Generation(message) = error else {
        panic!("expected a generation error");
    };
    assert!(
        message.contains("`FfiBridge` is generated for the shell API"),
        "unexpected message: {message}"
    );
}

/// Keeping one and dropping the other silently gave shells a single
/// `Delete` and a compile error far from the cause.
#[test]
fn two_types_cannot_share_a_generated_name() {
    let error = TypeRegistry::new()
        .register_type::<first::Delete>()
        .expect("should register the first type")
        .register_type::<second::Delete>()
        .err()
        .expect("should reject the clashing type");

    let TypeGenError::Generation(message) = error else {
        panic!("expected a generation error");
    };
    assert!(
        message.contains(r#"two types generate as "Delete""#),
        "unexpected message: {message}"
    );
    assert!(
        message.contains("first::Delete"),
        "unexpected message: {message}"
    );
    assert!(
        message.contains("second::Delete"),
        "unexpected message: {message}"
    );
}

/// The clash is just as real when the second type is reached through a
/// field of a registered type.
#[test]
fn a_nested_type_cannot_share_a_generated_name() {
    let error = TypeRegistry::new()
        .register_type::<first::Delete>()
        .expect("should register the first type")
        .register_type::<Holder>()
        .err()
        .expect("should reject the clashing type");

    let TypeGenError::Generation(message) = error else {
        panic!("expected a generation error");
    };
    assert!(
        message.contains(r#"two types generate as "Delete""#),
        "unexpected message: {message}"
    );
    assert!(
        message.contains("first::Delete"),
        "unexpected message: {message}"
    );
    assert!(
        message.contains("second::Delete"),
        "unexpected message: {message}"
    );
}

pub mod feature {
    use crux_core::{Command, macros::effect, render::RenderOperation};
    use facet::Facet;

    use super::{Event, ViewModel};

    #[effect(facet_typegen)]
    #[facet(facet_generate_attrs::namespace = "Feature")]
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

    #[allow(clippy::unsafe_derive_deserialize)]
    #[derive(Facet)]
    #[facet(facet_generate_attrs::namespace = "Feature")]
    pub struct Core {
        pub ok: String,
    }

    #[allow(clippy::unsafe_derive_deserialize)]
    #[derive(Facet)]
    #[facet(facet_generate_attrs::namespace = "Feature")]
    pub struct EffectHandler {
        pub whoops: String,
    }
}

pub mod other {
    use facet::Facet;

    #[allow(clippy::unsafe_derive_deserialize)]
    #[derive(Facet)]
    #[facet(facet_generate_attrs::namespace = "Other")]
    pub struct Core {
        pub ok: String,
    }
}

/// The handler API is in the namespace of the effect, so its names are
/// reserved there.
#[test]
fn a_handler_name_clashes_in_the_effect_namespace() {
    let error = TypeRegistry::new()
        .register_app::<feature::App>()
        .expect("should register the app")
        .register_type::<feature::EffectHandler>()
        .expect("should register the clashing type")
        .build()
        .err()
        .expect("should reject the clashing type");

    let TypeGenError::Generation(message) = error else {
        panic!("expected a generation error");
    };
    assert!(
        message.contains("`EffectHandler` is generated for the shell API"),
        "unexpected message: {message}"
    );
}

/// `Core` is in the namespace of `Request`, which is ROOT, so its name is
/// reserved there also when the effect is in a namespace.
#[test]
fn core_clashes_in_root_when_the_effect_is_in_a_namespace() {
    let error = TypeRegistry::new()
        .register_app::<feature::App>()
        .expect("should register the app")
        .register_type::<Core>()
        .expect("should register the clashing type")
        .build()
        .err()
        .expect("should reject the clashing type");

    let TypeGenError::Generation(message) = error else {
        panic!("expected a generation error");
    };
    assert!(
        message.contains("`Core` is generated for the shell API"),
        "unexpected message: {message}"
    );
}

/// The C# class of the `Dispatch(request)` extension method is in ROOT.
#[test]
fn a_type_cannot_be_called_like_the_csharp_dispatch_extensions() {
    let error = TypeRegistry::new()
        .register_app::<App>()
        .expect("should register the app")
        .register_type::<EffectDispatcherExtensions>()
        .expect("should register the clashing type")
        .build()
        .err()
        .expect("should reject the clashing type");

    let TypeGenError::Generation(message) = error else {
        panic!("expected a generation error");
    };
    assert!(
        message.contains("`EffectDispatcherExtensions` is generated for the shell API"),
        "unexpected message: {message}"
    );
}

#[test]
fn a_reserved_name_is_allowed_outside_its_namespace() {
    TypeRegistry::new()
        .register_app::<feature::App>()
        .expect("should register the app")
        .register_type::<feature::Core>()
        .expect("should register the effect-namespace type")
        .register_type::<EffectHandler>()
        .expect("should register the root type")
        .register_type::<other::Core>()
        .expect("should register the other-namespace type")
        .build()
        .expect("should allow reserved names outside their namespace");
}
