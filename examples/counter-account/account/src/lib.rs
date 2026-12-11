//! A packaged Crux app that signs a user in and out.
//!
//! The package is a full [`crux_core::App`]. A shell can run it standalone with
//! its own `Core`, or a host app can nest it. A host holds the package's
//! [`Effect`] in a variant marked `#[effect(nested)]`, and its [`Event`],
//! [`Model`] and [`ViewModel`] in fields or variants of its own types.
//!
//! The package stores the name of the signed-in user in the key-value store,
//! under the key [`USER_KEY`].
//!
//! A host learns when the signed-in user changes from the output events
//! [`OutputEvent::SignedIn`] and [`OutputEvent::SignedOut`]. The package sends
//! one of them in [`Event::Output`] with [`Command::event`] when a user signs
//! in, when a user signs out, and when the package loads a saved user at start.
//! The host translates them into events of its own when it lifts the package's
//! commands. When the package runs standalone, the output events come back to
//! the package, which ignores them.
//!
//! All the types that cross the FFI are in the `Account` namespace for type
//! generation. Thus the shell gets them in a module of their own, apart from
//! the types of the host.

// `#[derive(Facet)]` generates `unsafe` methods.
#![allow(clippy::unsafe_derive_deserialize)]

use crux_core::{
    Command,
    macros::effect,
    render::{RenderOperation, render},
};
use crux_kv::{
    error::DataResult,
    operation::{DeleteValue, GetValue, SetValue},
    store::KeyValue,
};
use facet::Facet;
use serde::{Deserialize, Serialize};

/// The key under which the package stores the name of the signed-in user.
pub const USER_KEY: &str = "account/user";

/// The events of the package.
#[derive(Facet, Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
#[repr(C)]
#[facet(facet_generate_attrs::namespace = "Account")]
pub enum Event {
    /// Load the saved user from the key-value store. Send this event once,
    /// when the app starts.
    Start,
    /// The user changed the text of the user name input.
    UserName(String),
    /// Sign in with the name in the input.
    SignIn,
    /// Sign out the current user.
    SignOut,

    /// An event that the shell never sends. It does not cross the FFI, and
    /// type generation does not emit it.
    #[serde(skip)]
    #[facet(skip)]
    Internal(#[facet(opaque)] InternalEvent),
    /// An output event for a host. The shell never sends it. It does not
    /// cross the FFI, and type generation does not emit it.
    #[serde(skip)]
    #[facet(skip)]
    Output(#[facet(opaque)] OutputEvent),
}

/// The events that commands of the package send to the package. The shell
/// never sends them.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum InternalEvent {
    /// The key-value store answered the read of the saved user.
    UserLoaded(DataResult),
    /// The key-value store answered a write or a delete of the saved user.
    UserStored(DataResult),
}

/// The events that the package sends for a host. When the package runs
/// standalone, the events come back to the package, which ignores them.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum OutputEvent {
    /// The user with this name is now signed in. The package sends this
    /// event after a sign in, and after it loads a saved user at start.
    SignedIn(String),
    /// No user is signed in now. The package sends this event after a sign
    /// out. It also sends it if a load of the saved user finds no user while
    /// a user is signed in.
    SignedOut,
}

impl From<OutputEvent> for Event {
    fn from(event: OutputEvent) -> Self {
        Self::Output(event)
    }
}

/// The state of the package.
#[derive(Default, Debug)]
pub struct Model {
    input: String,
    user: Option<String>,
    loading: bool,
}

impl Model {
    /// The name in the input, without the whitespace at each end.
    fn name(&self) -> &str {
        self.input.trim()
    }

    /// Whether the user can sign in with the name in the input.
    fn can_sign_in(&self) -> bool {
        !self.loading && self.user.is_none() && !self.name().is_empty()
    }
}

/// The data that the shell shows for the package.
#[derive(Facet, Serialize, Deserialize, Clone, Debug, Default, PartialEq, Eq)]
#[facet(facet_generate_attrs::namespace = "Account")]
pub struct ViewModel {
    /// The text of the user name input.
    pub input: String,
    /// The name of the signed-in user, or `None` if no user is signed in.
    pub user: Option<String>,
    /// Whether the shell enables the sign in button.
    pub can_sign_in: bool,
}

/// The effects of the package.
#[effect(facet_typegen)]
#[facet(facet_generate_attrs::namespace = "Account")]
pub enum Effect {
    /// Ask the shell to re-read the view model and repaint.
    Render(RenderOperation),
    /// Read the saved user from the key-value store.
    KvGet(GetValue),
    /// Save the signed-in user in the key-value store.
    KvSet(SetValue),
    /// Remove the saved user from the key-value store.
    KvDelete(DeleteValue),
}

/// The account app.
#[derive(Default)]
pub struct App;

impl crux_core::App for App {
    type Event = Event;
    type Model = Model;
    type ViewModel = ViewModel;
    type Effect = Effect;

    fn update(&self, event: Event, model: &mut Model) -> Command<Effect, Event> {
        match event {
            Event::Start => {
                model.loading = true;
                let load = KeyValue::get(USER_KEY)
                    .then_send(InternalEvent::UserLoaded)
                    .map_event(Event::Internal);
                render().and(load)
            }
            Event::Internal(InternalEvent::UserLoaded(result)) => {
                model.loading = false;
                let previous = model.user.take();
                // A missing value, a value that is not UTF-8 and an error of
                // the store all mean that no user is signed in.
                model.user = result
                    .ok()
                    .flatten()
                    .and_then(|bytes| String::from_utf8(bytes).ok())
                    .filter(|user| !user.is_empty());
                // If the package restores a saved user, it tells a host, as it
                // does after a sign in. If the load removes a signed-in user,
                // it tells a host that no user is signed in.
                let output = match (&model.user, previous) {
                    (Some(user), _) => Command::event(OutputEvent::SignedIn(user.clone()).into()),
                    (None, Some(_)) => Command::event(OutputEvent::SignedOut.into()),
                    (None, None) => Command::done(),
                };
                render().and(output)
            }
            Event::UserName(input) => {
                model.input = input;
                render()
            }
            Event::SignIn => {
                if !model.can_sign_in() {
                    return Command::done();
                }
                let user = model.name().to_string();
                model.input.clear();
                model.user = Some(user.clone());
                let save = KeyValue::set(USER_KEY, user.clone().into_bytes())
                    .then_send(InternalEvent::UserStored)
                    .map_event(Event::Internal);
                render()
                    .and(save)
                    .and(Command::event(OutputEvent::SignedIn(user).into()))
            }
            Event::SignOut => {
                if model.user.take().is_none() {
                    return Command::done();
                }
                let delete = KeyValue::delete(USER_KEY)
                    .then_send(InternalEvent::UserStored)
                    .map_event(Event::Internal);
                render()
                    .and(delete)
                    .and(Command::event(OutputEvent::SignedOut.into()))
            }
            // The package does not tell the user about a write or a delete
            // that fails. The next start then loads the user that the store
            // still holds.
            //
            // The output events are for a host. When the package runs
            // standalone, they come back to the package, which ignores them.
            Event::Internal(InternalEvent::UserStored(_))
            | Event::Output(OutputEvent::SignedIn(_) | OutputEvent::SignedOut) => Command::done(),
        }
    }

    fn view(&self, model: &Model) -> ViewModel {
        ViewModel {
            input: model.input.clone(),
            user: model.user.clone(),
            can_sign_in: model.can_sign_in(),
        }
    }
}

#[cfg(test)]
mod tests {
    use crux_core::App as _;
    use crux_kv::{
        Value,
        error::KeyValueError,
        operation::{GetValue, ValueResult},
    };

    use super::*;

    fn signed_in(user: &str) -> Model {
        Model {
            user: Some(user.to_string()),
            ..Model::default()
        }
    }

    #[test]
    fn start_loads_the_saved_user() {
        let app = App;
        let mut model = Model::default();

        let mut cmd = app.update(Event::Start, &mut model);

        assert!(model.loading);
        let event = cmd
            .expect_render()
            .resolve_kv_get(|op| {
                assert_eq!(
                    op,
                    &GetValue {
                        key: USER_KEY.to_string()
                    }
                );
                ValueResult::Ok(Value::Bytes(b"alice".to_vec()))
            })
            .expect_one_event();
        assert_eq!(
            event,
            Event::Internal(InternalEvent::UserLoaded(Ok(Some(b"alice".to_vec()))))
        );

        let mut cmd = app.update(event, &mut model);
        assert_eq!(model.user.as_deref(), Some("alice"));
        assert!(!model.loading);

        // The package tells a host that the saved user is signed in.
        cmd.expect_render();
        assert_eq!(
            cmd.expect_one_event(),
            Event::Output(OutputEvent::SignedIn("alice".to_string()))
        );
    }

    #[test]
    fn a_missing_user_leaves_the_user_signed_out() {
        let app = App;
        let mut model = Model {
            loading: true,
            ..Model::default()
        };

        // No user signs in, so the package sends no output event.
        app.update(
            Event::Internal(InternalEvent::UserLoaded(Ok(None))),
            &mut model,
        )
        .expect_only_render();

        assert_eq!(model.user.as_deref(), None);
        assert!(!model.loading);
    }

    #[test]
    fn a_store_error_leaves_the_user_signed_out() {
        let app = App;
        let mut model = Model {
            loading: true,
            ..Model::default()
        };

        let error = KeyValueError::Io {
            message: "disk full".to_string(),
        };
        app.update(
            Event::Internal(InternalEvent::UserLoaded(Err(error))),
            &mut model,
        )
        .expect_only_render();

        assert_eq!(model.user.as_deref(), None);
    }

    #[test]
    fn the_input_updates_the_view() {
        let app = App;
        let mut model = Model::default();

        app.update(Event::UserName("bob".to_string()), &mut model)
            .expect_only_render();

        assert_eq!(
            app.view(&model),
            ViewModel {
                input: "bob".to_string(),
                user: None,
                can_sign_in: true,
            }
        );
    }

    #[test]
    fn sign_in_saves_the_user() {
        let app = App;
        let mut model = Model {
            input: "  bob ".to_string(),
            ..Model::default()
        };

        let mut cmd = app.update(Event::SignIn, &mut model);

        assert_eq!(model.user.as_deref(), Some("bob"));
        cmd.expect_render();
        assert_eq!(
            app.view(&model),
            ViewModel {
                input: String::new(),
                user: Some("bob".to_string()),
                can_sign_in: false,
            }
        );

        // The package tells a host that the user is signed in.
        assert_eq!(
            cmd.expect_event(),
            Event::Output(OutputEvent::SignedIn("bob".to_string()))
        );

        let event = cmd
            .resolve_kv_set(|op| {
                assert_eq!(op.key, USER_KEY);
                assert_eq!(op.value, b"bob");
                ValueResult::Ok(Value::None)
            })
            .expect_one_event();
        app.update(event, &mut model).expect_done();
    }

    #[test]
    fn sign_in_with_an_empty_name_does_nothing() {
        let app = App;
        let mut model = Model {
            input: "   ".to_string(),
            ..Model::default()
        };

        app.update(Event::SignIn, &mut model).expect_done();

        assert_eq!(model.user.as_deref(), None);
    }

    #[test]
    fn sign_in_while_the_user_loads_does_nothing() {
        let app = App;
        let mut model = Model {
            input: "bob".to_string(),
            loading: true,
            ..Model::default()
        };

        app.update(Event::SignIn, &mut model).expect_done();

        assert_eq!(model.user.as_deref(), None);
    }

    #[test]
    fn sign_out_removes_the_saved_user() {
        let app = App;
        let mut model = signed_in("alice");

        let mut cmd = app.update(Event::SignOut, &mut model);

        assert_eq!(model.user.as_deref(), None);
        cmd.expect_render().expect_kv_delete_with(|op| {
            assert_eq!(op.key, USER_KEY);
        });
        // The package tells a host that no user is signed in.
        assert_eq!(
            cmd.expect_one_event(),
            Event::Output(OutputEvent::SignedOut)
        );
    }

    #[test]
    fn sign_out_with_no_user_does_nothing() {
        let app = App;
        let mut model = Model::default();

        app.update(Event::SignOut, &mut model).expect_done();
    }

    #[test]
    fn a_load_with_no_saved_user_signs_out_a_signed_in_user() {
        let app = App;
        let mut model = signed_in("alice");

        let mut cmd = app.update(
            Event::Internal(InternalEvent::UserLoaded(Ok(None))),
            &mut model,
        );

        assert_eq!(model.user.as_deref(), None);
        cmd.expect_render();
        assert_eq!(
            cmd.expect_one_event(),
            Event::Output(OutputEvent::SignedOut)
        );
    }

    #[test]
    fn the_package_ignores_its_output_events() {
        let app = App;
        let mut model = signed_in("alice");

        app.update(Event::Output(OutputEvent::SignedOut), &mut model)
            .expect_done();
        assert_eq!(model.user.as_deref(), Some("alice"));

        let mut model = Model::default();
        app.update(
            Event::Output(OutputEvent::SignedIn("bob".to_string())),
            &mut model,
        )
        .expect_done();
        assert_eq!(model.user.as_deref(), None);
    }
}
