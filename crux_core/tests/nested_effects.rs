//! SPIKE: nested effects. A host app embeds a packaged child app. The host's
//! effect enum holds the child's effect enum in a variant marked
//! `#[effect(nested)]`, and the requests of the child go over the bridge as
//! requests of the host.
//!
//! The child is a full `App`. It runs standalone with its own `Core`, or a host
//! holds it and gives it its events and its view.

// `#[derive(Facet)]` generates `unsafe` methods.
#![allow(clippy::unsafe_derive_deserialize)]

/// The packaged app: an account manager. It is a full `App`.
mod account {
    #![allow(clippy::unsafe_derive_deserialize)]

    use crux_core::{
        Command,
        macros::{Operation, effect},
        render::{RenderOperation, render},
    };
    use crux_http::protocol::HttpRequest;
    use facet::Facet;
    use serde::{Deserialize, Serialize};

    /// Ask the shell for an access token.
    #[derive(Operation, Facet, Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
    #[operation(request, output = String)]
    #[facet(facet_generate_attrs::namespace = "Account")]
    pub struct GetToken;

    #[effect(facet_typegen)]
    #[facet(facet_generate_attrs::namespace = "Account")]
    pub enum Effect {
        Http(HttpRequest),
        GetToken(GetToken),
        Render(RenderOperation),
    }

    #[derive(Facet, Debug, PartialEq, Eq, Serialize, Deserialize)]
    #[repr(C)]
    #[facet(facet_generate_attrs::namespace = "Account")]
    pub enum Event {
        SignIn,
        TokenReceived(String),
    }

    #[derive(Default)]
    pub struct Model {
        pub token: Option<String>,
    }

    #[derive(Facet, Debug, PartialEq, Eq, Serialize, Deserialize)]
    #[facet(facet_generate_attrs::namespace = "Account")]
    pub struct ViewModel {
        pub token: Option<String>,
    }

    #[derive(Default)]
    pub struct App;

    impl crux_core::App for App {
        type Event = Event;
        type Model = Model;
        type ViewModel = ViewModel;
        type Effect = Effect;

        fn update(&self, event: Event, model: &mut Model) -> Command<Effect, Event> {
            match event {
                Event::SignIn => {
                    Command::request_from_shell(GetToken).then_send(Event::TokenReceived)
                }
                Event::TokenReceived(token) => {
                    model.token = Some(token);
                    render()
                }
            }
        }

        fn view(&self, model: &Model) -> ViewModel {
            ViewModel {
                token: model.token.clone(),
            }
        }
    }
}

/// The host app, with its own `Render` and `Http`.
mod host {
    #![allow(clippy::unsafe_derive_deserialize)]

    use crux_core::{Command, macros::effect, render::RenderOperation};
    use crux_http::protocol::HttpRequest;
    use facet::Facet;
    use serde::{Deserialize, Serialize};

    use super::account;

    #[effect(facet_typegen)]
    pub enum Effect {
        Render(RenderOperation),
        Http(HttpRequest),
        #[effect(nested)]
        Account(account::Effect),
    }

    #[derive(Facet, Debug, Serialize, Deserialize)]
    #[repr(C)]
    pub enum Event {
        Account(account::Event),
    }

    /// The host's view model holds the view model of the child.
    #[derive(Facet, Debug, PartialEq, Eq, Serialize, Deserialize)]
    pub struct ViewModel {
        pub account: account::ViewModel,
    }

    /// The host's model holds the model of the child.
    #[derive(Default)]
    pub struct Model {
        pub account: account::Model,
    }

    /// The host holds the child app, and gives its events and its view to
    /// the child.
    #[derive(Default)]
    pub struct App {
        account: account::App,
    }

    impl crux_core::App for App {
        type Event = Event;
        type Model = Model;
        type ViewModel = ViewModel;
        type Effect = Effect;

        fn update(&self, event: Event, model: &mut Model) -> Command<Effect, Event> {
            match event {
                Event::Account(event) => self
                    .account
                    .update(event, &mut model.account)
                    .map_event(Event::Account)
                    // A render request of the child stays in
                    // `Effect::Account`. The shell treats it as a render.
                    .map_effect(Effect::Account),
            }
        }

        fn view(&self, model: &Model) -> ViewModel {
            ViewModel {
                account: self.account.view(&model.account),
            }
        }
    }
}

use crux_core::{
    App as _, Command, Core, EffectFFI,
    bridge::{Bridge, EffectId, Request},
};
use serde::{Serialize, de::DeserializeOwned};

use host::{EffectFfi, EffectTestExt as _};

fn wire_value(id: EffectId) -> u32 {
    let bytes = bincode::serialize(&id).expect("an id serializes");
    bincode::deserialize(&bytes).expect("an id is a u32 on the wire")
}

fn requests<Ffi: Serialize + DeserializeOwned>(bytes: &[u8]) -> Vec<Request<Ffi>> {
    bincode::deserialize(bytes).expect("the bridge sends requests")
}

/// Sends `SignIn` to the child through the host, and returns the request for
/// `GetToken`.
fn sign_in(bridge: &Bridge<host::App>) -> Request<EffectFfi> {
    let event = bincode::serialize(&host::Event::Account(account::Event::SignIn)).unwrap();
    let mut out = vec![];
    bridge
        .update(&event, &mut out)
        .expect("the event is processed");

    let mut requests = requests::<EffectFfi>(&out);
    assert_eq!(requests.len(), 1);
    let request = requests.remove(0);
    assert!(
        matches!(
            request.effect,
            EffectFfi::Account(account::EffectFfi::GetToken(account::GetToken))
        ),
        "expected the child's GetToken, got {:?}",
        bincode::serialize(&request.effect)
    );
    request
}

/// The first effect of `cmd`.
fn first_effect<Effect: Send + 'static, Event: Send + 'static>(
    mut cmd: Command<Effect, Event>,
) -> Effect {
    cmd.effects().next().expect("the command has an effect")
}

/// A command that sends `operation` and ignores its output.
fn request<Effect, Op>(operation: Op) -> Command<Effect, ()>
where
    Op: crux_core::capability::Operation,
    Effect: From<crux_core::Request<Op>> + Send + 'static,
{
    Command::request_from_shell(operation).then_send(|_| ())
}

#[test]
fn variant_indices_are_flat() {
    // Render, Http, then the three variants of the child.
    assert_eq!(<host::Effect as EffectFFI>::VARIANT_COUNT, 5);
    assert_eq!(host::Effect::variant_name(0), Some("Render"));
    assert_eq!(host::Effect::variant_name(1), Some("Http"));
    assert_eq!(host::Effect::variant_name(2), Some("Http"));
    assert_eq!(host::Effect::variant_name(3), Some("GetToken"));
    assert_eq!(host::Effect::variant_name(4), Some("Render"));
    assert_eq!(host::Effect::variant_name(5), None);

    // The index of each effect value is the flat index of its variant.
    let http = || crux_http::protocol::HttpRequest::get("https://example.com").build();
    let effects = [
        first_effect(crux_core::render::render::<host::Effect, ()>()),
        first_effect(request::<host::Effect, _>(http())),
        host::Effect::Account(first_effect(request::<account::Effect, _>(http()))),
        host::Effect::Account(first_effect(request::<account::Effect, _>(
            account::GetToken,
        ))),
        host::Effect::Account(first_effect(
            crux_core::render::render::<account::Effect, ()>(),
        )),
    ];
    for (index, effect) in effects.iter().enumerate() {
        assert_eq!(
            usize::from(effect.variant_index()),
            index,
            "unexpected index for `{}`",
            host::Effect::variant_name(effect.variant_index()).unwrap_or("?")
        );
    }
}

#[test]
fn a_child_request_round_trips_through_the_bridge() {
    let bridge = Bridge::<host::App>::new(Core::default());

    let request = sign_in(&bridge);

    // The variant index in the top 8 bits is the flat index of `GetToken`.
    assert_eq!(wire_value(request.id) >> 24, 3);

    let token = bincode::serialize(&"secret".to_string()).unwrap();
    let mut out = vec![];
    bridge
        .resolve(request.id, &token, &mut out)
        .expect("the child's request resolves");

    // The child's command continued: it sent `TokenReceived`, which rendered.
    // The render reaches the shell inside the nested variant, as
    // `Account(Render)`.
    let requests = requests::<EffectFfi>(&out);
    assert_eq!(requests.len(), 1);
    assert!(matches!(
        requests[0].effect,
        EffectFfi::Account(account::EffectFfi::Render(_))
    ));

    let mut view = vec![];
    bridge.view(&mut view).expect("the view serializes");
    let view: host::ViewModel = bincode::deserialize(&view).unwrap();
    assert_eq!(view.account.token.as_deref(), Some("secret"));
}

/// The same child `App`, run standalone through its own `Core` and bridge.
/// Its requests carry the child's own `EffectFfi`, and the variant index is
/// the child's own index.
#[test]
fn the_child_runs_standalone() {
    let bridge = Bridge::<account::App>::new(Core::default());

    let event = bincode::serialize(&account::Event::SignIn).unwrap();
    let mut out = vec![];
    bridge
        .update(&event, &mut out)
        .expect("the event is processed");
    let mut sent = requests::<account::EffectFfi>(&out);
    assert_eq!(sent.len(), 1);
    let request = sent.remove(0);
    assert!(matches!(
        request.effect,
        account::EffectFfi::GetToken(account::GetToken)
    ));
    // `GetToken` is variant 1 of the child, not the flat index 3 of the host.
    assert_eq!(wire_value(request.id) >> 24, 1);

    let token = bincode::serialize(&"secret".to_string()).unwrap();
    let mut out = vec![];
    bridge
        .resolve(request.id, &token, &mut out)
        .expect("the request resolves");

    // The render is the child's own `Render`, with no host variant around it.
    let requests = requests::<account::EffectFfi>(&out);
    assert_eq!(requests.len(), 1);
    assert!(matches!(requests[0].effect, account::EffectFfi::Render(_)));

    let mut view = vec![];
    bridge.view(&mut view).expect("the view serializes");
    let view: account::ViewModel = bincode::deserialize(&view).unwrap();
    assert_eq!(view.token.as_deref(), Some("secret"));
}

#[test]
fn an_error_names_the_child_variant() {
    let bridge = Bridge::<host::App>::new(Core::default());
    let request = sign_in(&bridge);

    // The same request, relabelled as the host's `Http` (flat index 1).
    let mangled = EffectId::from((wire_value(request.id) & 0x00ff_ffff) | (1 << 24));
    let token = bincode::serialize(&"secret".to_string()).unwrap();
    let error = bridge
        .resolve(mangled, &token, &mut vec![])
        .expect_err("the wrong effect is rejected");
    let message = error.to_string();
    assert!(
        message.ends_with(&format!(
            "expects `GetToken` (variant 3), but response id {:#010x} carries `Http` (variant 1).",
            wire_value(mangled)
        )),
        "unexpected message: {message}"
    );

    // Relabelled as the child's `Http` (flat index 2): the name alone does not
    // tell the two `Http` variants apart, only the index does.
    let mangled = EffectId::from((wire_value(request.id) & 0x00ff_ffff) | (2 << 24));
    let error = bridge
        .resolve(mangled, &token, &mut vec![])
        .expect_err("the wrong effect is rejected");
    assert!(error.to_string().ends_with("carries `Http` (variant 2)."));

    // An index past the child's variants.
    let mangled = EffectId::from((wire_value(request.id) & 0x00ff_ffff) | (5 << 24));
    let error = bridge
        .resolve(mangled, &token, &mut vec![])
        .expect_err("an unknown index is rejected");
    assert!(
        error.to_string().contains("has only 5 variants"),
        "unexpected message: {error}"
    );
}

/// A child's command, lifted to the host. The test helpers of the host return
/// the child effect, and the child's own helpers do the rest.
#[test]
fn test_helpers_return_the_child_effect() {
    let mut model = account::Model::default();
    let mut cmd: Command<host::Effect, host::Event> = account::App
        .update(account::Event::SignIn, &mut model)
        .map_event(host::Event::Account)
        .map_effect(host::Effect::from);

    let mut request = cmd.expect_only_account().expect_get_token();
    assert_eq!(request.operation, account::GetToken);
    request.resolve("secret".to_string()).unwrap();

    let event = cmd.expect_one_event();
    assert!(matches!(
        event,
        host::Event::Account(account::Event::TokenReceived(ref token)) if token == "secret"
    ));
}

/// The generated `From<account::Effect>` wraps the child effect in the nested
/// variant, as the variant constructor does. A render request of the child
/// stays in `Account(Render)` with either one, so a host cannot lose a render
/// by its choice of `map_effect`.
#[test]
fn from_and_the_variant_constructor_give_the_same_nested_render() {
    let mut model = account::Model::default();
    let render = |model: &mut account::Model| {
        account::App
            .update(account::Event::TokenReceived("t".into()), model)
            .map_event(host::Event::Account)
    };

    let mut from = render(&mut model).map_effect(host::Effect::from);
    from.expect_only_account().expect_render();

    let mut wrapped = render(&mut model).map_effect(host::Effect::Account);
    wrapped.expect_only_account().expect_render();
}

/// Two levels of nesting: the host holds `Account`, which holds `Profile`.
mod two_levels {
    #![allow(clippy::unsafe_derive_deserialize)]

    /// The innermost packaged app.
    pub mod profile {
        use crux_core::{
            Command,
            macros::{Operation, effect},
            render::{RenderOperation, render},
        };
        use facet::Facet;
        use serde::{Deserialize, Serialize};

        /// Ask the shell for the URL of the user's avatar.
        #[derive(Operation, Facet, Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
        #[operation(request, output = String)]
        #[facet(facet_generate_attrs::namespace = "Profile")]
        pub struct GetAvatar;

        #[effect(facet_typegen)]
        #[facet(facet_generate_attrs::namespace = "Profile")]
        pub enum Effect {
            Render(RenderOperation),
            GetAvatar(GetAvatar),
        }

        #[derive(Facet, Debug, PartialEq, Eq, Serialize, Deserialize)]
        #[repr(C)]
        #[facet(facet_generate_attrs::namespace = "Profile")]
        pub enum Event {
            Load,
            AvatarReceived(String),
        }

        #[derive(Default)]
        pub struct Model {
            pub avatar: Option<String>,
        }

        #[derive(Facet, Debug, PartialEq, Eq, Serialize, Deserialize)]
        #[facet(facet_generate_attrs::namespace = "Profile")]
        pub struct ViewModel {
            pub avatar: Option<String>,
        }

        #[derive(Default)]
        pub struct App;

        impl crux_core::App for App {
            type Event = Event;
            type Model = Model;
            type ViewModel = ViewModel;
            type Effect = Effect;

            fn update(&self, event: Event, model: &mut Model) -> Command<Effect, Event> {
                match event {
                    Event::Load => {
                        Command::request_from_shell(GetAvatar).then_send(Event::AvatarReceived)
                    }
                    Event::AvatarReceived(avatar) => {
                        model.avatar = Some(avatar);
                        render()
                    }
                }
            }

            fn view(&self, model: &Model) -> ViewModel {
                ViewModel {
                    avatar: model.avatar.clone(),
                }
            }
        }
    }

    /// The middle app. It holds `Profile`.
    pub mod account {
        use crux_core::{
            Command,
            macros::{Operation, effect},
        };
        use facet::Facet;
        use serde::{Deserialize, Serialize};

        use super::profile;

        /// Ask the shell for an access token.
        #[derive(Operation, Facet, Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
        #[operation(request, output = String)]
        #[facet(facet_generate_attrs::namespace = "Account")]
        pub struct GetToken;

        #[effect(facet_typegen)]
        #[facet(facet_generate_attrs::namespace = "Account")]
        pub enum Effect {
            GetToken(GetToken),
            #[effect(nested)]
            Profile(profile::Effect),
        }

        #[derive(Facet, Debug, PartialEq, Eq, Serialize, Deserialize)]
        #[repr(C)]
        #[facet(facet_generate_attrs::namespace = "Account")]
        pub enum Event {
            Profile(profile::Event),
        }

        #[derive(Default)]
        pub struct Model {
            pub profile: profile::Model,
        }

        #[derive(Facet, Debug, PartialEq, Eq, Serialize, Deserialize)]
        #[facet(facet_generate_attrs::namespace = "Account")]
        pub struct ViewModel {
            pub profile: profile::ViewModel,
        }

        #[derive(Default)]
        pub struct App {
            profile: profile::App,
        }

        impl crux_core::App for App {
            type Event = Event;
            type Model = Model;
            type ViewModel = ViewModel;
            type Effect = Effect;

            fn update(&self, event: Event, model: &mut Model) -> Command<Effect, Event> {
                match event {
                    Event::Profile(event) => self
                        .profile
                        .update(event, &mut model.profile)
                        .map_event(Event::Profile)
                        .map_effect(Effect::Profile),
                }
            }

            fn view(&self, model: &Model) -> ViewModel {
                ViewModel {
                    profile: self.profile.view(&model.profile),
                }
            }
        }
    }

    /// The host. It holds `Account`.
    pub mod host {
        use crux_core::{Command, macros::effect, render::RenderOperation};
        use crux_http::protocol::HttpRequest;
        use facet::Facet;
        use serde::{Deserialize, Serialize};

        use super::account;

        #[effect(facet_typegen)]
        pub enum Effect {
            Render(RenderOperation),
            Http(HttpRequest),
            #[effect(nested)]
            Account(account::Effect),
        }

        #[derive(Facet, Debug, Serialize, Deserialize)]
        #[repr(C)]
        pub enum Event {
            Account(account::Event),
        }

        #[derive(Facet, Debug, PartialEq, Eq, Serialize, Deserialize)]
        pub struct ViewModel {
            pub account: account::ViewModel,
        }

        #[derive(Default)]
        pub struct Model {
            pub account: account::Model,
        }

        #[derive(Default)]
        pub struct App {
            account: account::App,
        }

        impl crux_core::App for App {
            type Event = Event;
            type Model = Model;
            type ViewModel = ViewModel;
            type Effect = Effect;

            fn update(&self, event: Event, model: &mut Model) -> Command<Effect, Event> {
                match event {
                    Event::Account(event) => self
                        .account
                        .update(event, &mut model.account)
                        .map_event(Event::Account)
                        .map_effect(Effect::Account),
                }
            }

            fn view(&self, model: &Model) -> ViewModel {
                ViewModel {
                    account: self.account.view(&model.account),
                }
            }
        }
    }
}

/// A request of the innermost app goes over the host's bridge with its flat
/// index, and its resolve continues the innermost command.
#[test]
fn a_request_two_levels_down_round_trips_through_the_bridge() {
    use two_levels::{account, host, profile};

    // Render, Http, then `Account`: GetToken, then `Profile`: Render,
    // GetAvatar.
    assert_eq!(<host::Effect as EffectFFI>::VARIANT_COUNT, 5);
    assert_eq!(host::Effect::variant_name(2), Some("GetToken"));
    assert_eq!(host::Effect::variant_name(3), Some("Render"));
    assert_eq!(host::Effect::variant_name(4), Some("GetAvatar"));

    let bridge = Bridge::<host::App>::new(Core::default());
    let event = bincode::serialize(&host::Event::Account(account::Event::Profile(
        profile::Event::Load,
    )))
    .unwrap();
    let mut out = vec![];
    bridge
        .update(&event, &mut out)
        .expect("the event is processed");

    let mut sent = requests::<host::EffectFfi>(&out);
    assert_eq!(sent.len(), 1);
    let request = sent.remove(0);
    assert!(matches!(
        request.effect,
        host::EffectFfi::Account(account::EffectFfi::Profile(profile::EffectFfi::GetAvatar(
            profile::GetAvatar
        )))
    ));
    // The flat index of `GetAvatar` in the host.
    assert_eq!(wire_value(request.id) >> 24, 4);

    let avatar = bincode::serialize(&"avatar.png".to_string()).unwrap();
    let mut out = vec![];
    bridge
        .resolve(request.id, &avatar, &mut out)
        .expect("the innermost request resolves");

    // The innermost command continued and rendered. The render reaches the
    // shell inside both nested variants.
    let sent = requests::<host::EffectFfi>(&out);
    assert_eq!(sent.len(), 1);
    assert!(matches!(
        sent[0].effect,
        host::EffectFfi::Account(account::EffectFfi::Profile(profile::EffectFfi::Render(_)))
    ));
    // A render is a notification, and every notification carries id 0, so
    // its id has no variant index to check.
    assert_eq!(wire_value(sent[0].id), 0);

    let mut view = vec![];
    bridge.view(&mut view).expect("the view serializes");
    let view: host::ViewModel = bincode::deserialize(&view).unwrap();
    assert_eq!(view.account.profile.avatar.as_deref(), Some("avatar.png"));
}
