#![allow(clippy::unsafe_derive_deserialize)]

use crux_core::{
    Command,
    macros::effect,
    render::RenderOperation,
    type_generation::facet::{Config, TypeRegistry},
};
use facet::Facet;

use super::toolchain::swift_build;

/// The grandchild app. It declares no namespace. The child gives it the
/// namespace `Profile`, from the name of its variant.
mod profile {
    #![allow(clippy::unsafe_derive_deserialize)]

    use crux_core::{Command, macros::effect, render::RenderOperation};
    use crux_http::protocol::HttpRequest;
    use facet::Facet;

    #[effect(facet_typegen)]
    pub enum Effect {
        Http(HttpRequest),
        Render(RenderOperation),
    }

    #[derive(Facet)]
    #[repr(C)]
    pub enum Event {
        Load,
    }

    /// `Serialize` and `Deserialize` let a host operation return it.
    #[derive(Facet, serde::Serialize, serde::Deserialize)]
    pub struct ViewModel {
        pub name: String,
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
            ViewModel {
                name: String::new(),
            }
        }
    }
}

/// The child app, which nests the grandchild. It declares no namespace. The
/// host gives it the namespace `Account`.
mod account {
    #![allow(clippy::unsafe_derive_deserialize)]

    use crux_core::{Command, macros::effect, render::RenderOperation};
    use facet::Facet;

    use super::profile;

    #[effect(facet_typegen)]
    pub enum Effect {
        Render(RenderOperation),
        #[effect(nested(app = profile::App))]
        Profile(profile::Effect),
    }

    #[derive(Facet)]
    #[repr(C)]
    #[allow(dead_code)]
    pub enum Event {
        Profile(profile::Event),
    }

    #[derive(Facet)]
    pub struct ViewModel {
        pub profile: profile::ViewModel,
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
            ViewModel {
                profile: profile::ViewModel {
                    name: String::new(),
                },
            }
        }
    }
}

#[derive(Facet)]
#[repr(C)]
#[allow(dead_code)]
pub enum Event {
    Account(account::Event),
}

#[derive(Facet)]
pub struct ViewModel {
    pub account: account::ViewModel,
}

#[effect(facet_typegen)]
pub enum Effect {
    Render(RenderOperation),
    #[effect(nested(app = account::App))]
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
        ViewModel {
            account: account::ViewModel {
                profile: profile::ViewModel {
                    name: String::new(),
                },
            },
        }
    }
}

/// The host pins the types of the child, and the child pins the types of
/// the grandchild, before the host's `Event` and `ViewModel` reach them. The
/// grandchild's namespace is `Profile`, from its own variant name, not a
/// dotted name.
#[test]
fn each_level_is_in_the_namespace_of_its_variant() {
    let names = super::facet_nested_effect::registered(
        TypeRegistry::new()
            .register_app::<App>()
            .expect("should register the host app")
            .build()
            .expect("should build the registry"),
    );
    for name in [
        "ROOT::Effect",
        "ROOT::Event",
        "ROOT::ViewModel",
        "Account::Effect",
        "Account::Event",
        "Account::ViewModel",
        "Profile::Effect",
        "Profile::Event",
        "Profile::ViewModel",
    ] {
        assert!(
            names.iter().any(|n| n == name),
            "expected {name} in {names:?}"
        );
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

/// A host that nests `Profile` directly as `Me`, and also through `Account`,
/// which nests it as `Profile`. The two variants give the grandchild two
/// different namespaces.
mod profile_twice {
    use crux_core::{Command, macros::effect, render::RenderOperation};
    use facet::Facet;

    use super::{account, profile};

    #[derive(Facet)]
    #[repr(C)]
    #[allow(dead_code)]
    pub enum Event {
        Start,
    }

    #[derive(Facet)]
    pub struct ViewModel;

    #[effect(facet_typegen)]
    pub enum Effect {
        Render(RenderOperation),
        #[effect(nested(app = account::App))]
        Account(account::Effect),
        #[effect(nested(app = profile::App))]
        Me(profile::Effect),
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

/// One app nested under two variants with different names gets two pins,
/// which is an error. The same `namespace = "..."` on both variants fixes it.
#[test]
fn one_app_in_two_namespaces_is_rejected() {
    let Err(error) = TypeRegistry::new().register_app::<profile_twice::App>() else {
        panic!("expected the registry to reject two namespaces for `Profile`");
    };
    let message = error.to_string();
    assert!(
        message.contains(
            r#"`typegen::facet_nested_effect_two_levels::profile::Effect` is in two nested effects, in the namespaces `Profile` and `Me`. If two `#[effect(nested(...))]` variants hold the same app or effect, give both the same `namespace = "..."`. Cause: "#
        ),
        "unexpected error: {message}"
    );
    assert!(
        message.contains(r#"generates as "Effect" in two namespaces, "Me" and "Profile""#),
        "unexpected error: {message}"
    );
}

/// A host with an operation whose output is the `ViewModel` of the
/// grandchild. The host registers its operations before the child registers
/// the types of the grandchild.
mod host_reaches_the_grandchild {
    #![allow(clippy::unsafe_derive_deserialize)]

    use crux_core::{
        Command,
        macros::{Operation, effect},
        render::RenderOperation,
    };
    use facet::Facet;
    use serde::{Deserialize, Serialize};

    use super::{account, profile};

    /// Ask the shell for a cached profile.
    #[derive(Operation, Facet, Debug, Clone, Serialize, Deserialize)]
    #[operation(request, output = profile::ViewModel)]
    pub struct GetCachedProfile;

    #[derive(Facet)]
    #[repr(C)]
    #[allow(dead_code)]
    pub enum Event {
        Account(account::Event),
    }

    #[derive(Facet)]
    pub struct ViewModel {
        pub account: account::ViewModel,
    }

    #[effect(facet_typegen)]
    pub enum Effect {
        Render(RenderOperation),
        GetCachedProfile(GetCachedProfile),
        #[effect(nested(app = account::App))]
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
            ViewModel {
                account: account::ViewModel {
                    profile: profile::ViewModel {
                        name: String::new(),
                    },
                },
            }
        }
    }
}

/// A host operation can refer to a type of the grandchild. `register_app`
/// pins the types of every nested app before it registers anything, so the
/// `ViewModel` of the grandchild is in `Profile`, and the host's operation
/// refers to it there.
#[test]
fn a_host_operation_can_refer_to_a_grandchild_type() {
    let generator = TypeRegistry::new()
        .register_app::<host_reaches_the_grandchild::App>()
        .expect("should register the host app")
        .build()
        .expect("should build the registry");
    let output = generator.effects()[0].variants[1].output.clone();
    assert_eq!(
        output,
        Some(crux_core::type_generation::facet::Format::TypeName(
            crux_core::type_generation::facet::QualifiedTypeName::namespaced(
                "Profile".to_string(),
                "ViewModel".to_string()
            )
        ))
    );
    let names = super::facet_nested_effect::registered(generator);
    assert!(
        names.iter().any(|n| n == "Profile::ViewModel"),
        "expected Profile::ViewModel in {names:?}"
    );
}

/// Two children of one host. An operation of the first child returns the
/// `ViewModel` of the second.
mod siblings {
    #![allow(clippy::unsafe_derive_deserialize)]

    use crux_core::{Command, macros::effect, render::RenderOperation};
    use facet::Facet;

    use super::profile;

    /// The first child. Its operation refers to a type of the second child.
    pub mod first {
        use crux_core::{
            Command,
            macros::{Operation, effect},
            render::RenderOperation,
        };
        use facet::Facet;
        use serde::{Deserialize, Serialize};

        use super::profile;

        /// Ask the shell for the profile that the second child shows.
        #[derive(Operation, Facet, Debug, Clone, Serialize, Deserialize)]
        #[operation(request, output = profile::ViewModel)]
        pub struct PeekProfile;

        #[effect(facet_typegen)]
        pub enum Effect {
            Render(RenderOperation),
            PeekProfile(PeekProfile),
        }

        #[derive(Facet)]
        #[repr(C)]
        pub enum Event {
            Start,
        }

        #[derive(Facet)]
        pub struct ViewModel {
            pub ready: bool,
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
                ViewModel { ready: false }
            }
        }
    }

    #[derive(Facet)]
    #[repr(C)]
    #[allow(dead_code)]
    pub enum Event {
        First(first::Event),
        Profile(profile::Event),
    }

    #[derive(Facet)]
    pub struct ViewModel {
        pub first: first::ViewModel,
        pub profile: profile::ViewModel,
    }

    #[effect(facet_typegen)]
    pub enum Effect {
        Render(RenderOperation),
        #[effect(nested(app = first::App))]
        First(first::Effect),
        #[effect(nested(app = profile::App))]
        Profile(profile::Effect),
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
            ViewModel {
                first: first::ViewModel { ready: false },
                profile: profile::ViewModel {
                    name: String::new(),
                },
            }
        }
    }
}

/// An operation of an earlier child can refer to a type of a later child.
/// The pins of both children come before the registration of either.
#[test]
fn an_earlier_sibling_can_refer_to_a_type_of_a_later_one() {
    let names = super::facet_nested_effect::registered(
        TypeRegistry::new()
            .register_app::<siblings::App>()
            .expect("should register the host app")
            .build()
            .expect("should build the registry"),
    );
    for name in [
        "First::PeekProfile",
        "First::ViewModel",
        "Profile::ViewModel",
    ] {
        assert!(
            names.iter().any(|n| n == name),
            "expected {name} in {names:?}"
        );
    }
}

/// A type of a nested app that the user registers before `register_app` is
/// already in ROOT when the pin comes.
#[test]
fn a_type_registered_before_the_app_is_rejected() {
    let mut registry = TypeRegistry::new();
    registry
        .register_type::<profile::ViewModel>()
        .expect("should register the type");
    let Err(error) = registry.register_app::<App>() else {
        panic!("expected the pin of the grandchild's `ViewModel` to fail");
    };
    assert!(
        error.to_string().contains(
            r#"the host can't put `typegen::facet_nested_effect_two_levels::profile::ViewModel` in the namespace `Profile`, because the registry already holds it in the namespace `ROOT`. A call to `register_type` before `register_app` can do this. Call `register_app` first, or give the type the attribute `#[facet(fg::namespace = "Profile")]`. Cause: "#
        ),
        "unexpected error: {error}"
    );
}
