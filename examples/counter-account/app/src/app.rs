//! A counter for each user. The host app nests the `account` package, which
//! signs the user in and out.
//!
//! The host gives the package its events and its part of the model. The host
//! learns when a user signs in or out from the output events of the package,
//! [`account::OutputEvent::SignedIn`] and [`account::OutputEvent::SignedOut`].
//! When the host lifts the package's commands, it translates these events into
//! [`InternalEvent::UserChanged`]. The host keeps the signed-in user in its own
//! model.
//!
//! The host gives the package its namespace in type generation with
//! `#[effect(nested(app = account::App))]`, so the package has no type
//! generation attributes of its own.

use crux_core::{
    Command,
    macros::effect,
    render::{RenderOperation, render},
};
use crux_kv::{
    error::DataResult,
    operation::{GetValue, SetValue},
    store::KeyValue,
};
use facet::Facet;
use serde::{Deserialize, Serialize};

/// The key under which the host stores the count of `user`.
#[must_use]
pub fn count_key(user: &str) -> String {
    format!("count/{user}")
}

/// The events of the host.
#[derive(Facet, Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
#[repr(C)]
pub enum Event {
    /// Start the app. Send this event once, when the app starts. The host
    /// sends the start event of the package to the package.
    Start,
    /// Add one to the count of the signed-in user.
    Increment,
    /// Subtract one from the count of the signed-in user.
    Decrement,
    /// An event of the account package.
    Account(account::Event),

    /// An event that the shell never sends. It does not cross the FFI, and
    /// type generation does not emit it.
    #[serde(skip)]
    #[facet(skip)]
    Internal(#[facet(opaque)] InternalEvent),
}

/// The events of the host that the shell never sends. Commands of the host
/// send them.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum InternalEvent {
    /// The key-value store answered the read of the count of `user`.
    CountLoaded { user: String, result: DataResult },
    /// The key-value store answered a write of the count.
    CountSaved(DataResult),
    /// The account package signed a user in, or signed the user out. The
    /// host makes this event from the output events of the package.
    UserChanged(Option<String>),
}

/// The state of the host.
#[derive(Default, Debug)]
pub struct Model {
    account: account::Model,
    /// The signed-in user, from the output events of the account package.
    user: Option<String>,
    /// The count of the signed-in user. It is `None` if no user is signed
    /// in, or while the host loads the count.
    count: Option<isize>,
}

/// The data that the shell shows.
#[derive(Facet, Serialize, Deserialize, Clone, Debug, Default, PartialEq, Eq)]
pub struct ViewModel {
    /// The view model of the account package.
    pub account: account::ViewModel,
    /// The count of the signed-in user. It is `None` if no user is signed
    /// in, or while the host loads the count.
    pub count: Option<String>,
}

/// The effects of the host.
#[effect(facet_typegen)]
pub enum Effect {
    /// Ask the shell to re-read the view model and repaint.
    Render(RenderOperation),
    /// Read the count of the signed-in user from the key-value store.
    KvGet(GetValue),
    /// Save the count of the signed-in user in the key-value store.
    KvSet(SetValue),
    /// Sign the user in and out, and keep the signed-in user in the
    /// key-value store. The account package sends these effects.
    #[effect(nested(app = account::App))]
    Account(account::Effect),
}

/// The host app. It holds the account package.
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
            Event::Start => self.update_account(account::Event::Start, model),
            Event::Account(event) => self.update_account(event, model),
            Event::Internal(InternalEvent::UserChanged(user)) => {
                model.count = None;
                model.user.clone_from(&user);
                // Load the count of the new user, or show that no user is
                // signed in.
                user.map_or_else(render, |user| {
                    KeyValue::get(count_key(&user))
                        .then_send(move |result| InternalEvent::CountLoaded { user, result })
                        .map_event(Event::Internal)
                })
            }
            Event::Internal(InternalEvent::CountLoaded { user, result }) => {
                // A late answer for a user who signed out changes nothing.
                if model.user.as_deref() != Some(user.as_str()) {
                    return Command::done();
                }
                model.count = Some(parse_count(result));
                render()
            }
            Event::Increment => change_count(model, 1),
            Event::Decrement => change_count(model, -1),
            // The host does not tell the user about a write that fails.
            Event::Internal(InternalEvent::CountSaved(_)) => Command::done(),
        }
    }

    fn view(&self, model: &Model) -> ViewModel {
        ViewModel {
            account: self.account.view(&model.account),
            count: model.count.map(|count| count.to_string()),
        }
    }
}

impl App {
    /// Gives `event` to the account package, and lifts the package's
    /// command. Translates the output events of the package into
    /// [`InternalEvent::UserChanged`]. The inner `match` has an arm for each
    /// output event. If an output event is added to the package, the host does
    /// not compile until the event is handled.
    fn update_account(&self, event: account::Event, model: &mut Model) -> Command<Effect, Event> {
        use crux_core::App as _;

        self.account
            .update(event, &mut model.account)
            .map_event(|event| match event {
                account::Event::Output(output) => Event::Internal(match output {
                    account::OutputEvent::SignedIn(user) => InternalEvent::UserChanged(Some(user)),
                    account::OutputEvent::SignedOut => InternalEvent::UserChanged(None),
                }),
                event => Event::Account(event),
            })
            .map_effect(Effect::Account)
    }
}

/// Adds `delta` to the count and saves it. Does nothing if no user is signed
/// in, or while the host loads the count.
fn change_count(model: &mut Model, delta: isize) -> Command<Effect, Event> {
    let (Some(user), Some(count)) = (model.user.as_deref(), model.count.as_mut()) else {
        return Command::done();
    };
    *count = count.saturating_add(delta);
    let save = KeyValue::set(count_key(user), count.to_string().into_bytes())
        .then_send(InternalEvent::CountSaved)
        .map_event(Event::Internal);
    render().and(save)
}

/// Reads a count from the key-value store. A missing value, a value that is
/// not a number and an error of the store all give 0.
fn parse_count(result: DataResult) -> isize {
    result
        .ok()
        .flatten()
        .and_then(|bytes| String::from_utf8(bytes).ok())
        .and_then(|text| text.parse().ok())
        .unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use crux_core::App as _;
    use crux_kv::{
        Value,
        operation::{GetValue, ValueResult},
    };

    use super::*;

    fn bytes(text: &str) -> ValueResult {
        ValueResult::Ok(Value::Bytes(text.as_bytes().to_vec()))
    }

    /// Signs `user` in through the account package, and loads `count` as the
    /// saved count of the user.
    fn signed_in(app: &App, user: &str, count: &str) -> Model {
        let mut model = Model::default();
        let _ = app.update(
            Event::Account(account::Event::UserName(user.to_string())),
            &mut model,
        );

        let mut cmd = app.update(Event::Account(account::Event::SignIn), &mut model);
        cmd.expect_account().expect_render();
        cmd.expect_account().expect_kv_set();
        let event = cmd.expect_one_event();

        let mut cmd = app.update(event, &mut model);
        let event = cmd.resolve_kv_get(|_| bytes(count)).expect_one_event();
        app.update(event, &mut model).expect_only_render();

        model
    }

    /// Signs the user out through the account package.
    fn sign_out(app: &App, model: &mut Model) {
        let mut cmd = app.update(Event::Account(account::Event::SignOut), model);
        cmd.expect_account().expect_render();
        cmd.expect_account().expect_kv_delete();
        let event = cmd.expect_one_event();
        app.update(event, model).expect_only_render();
    }

    #[test]
    fn start_loads_the_user_then_the_count() {
        let app = App::default();
        let mut model = Model::default();

        let mut cmd = app.update(Event::Start, &mut model);

        // The package renders and reads the saved user.
        cmd.expect_account().expect_render();
        let mut request = cmd.expect_only_account().expect_kv_get();
        assert_eq!(request.operation.key, account::USER_KEY);
        request.resolve(bytes("alice")).unwrap();

        let event = cmd.expect_one_event();
        assert_eq!(
            event,
            Event::Account(account::Event::Internal(
                account::InternalEvent::UserLoaded(Ok(Some(b"alice".to_vec())))
            ))
        );

        // The package renders and sends `SignedIn`, which the host
        // translates.
        let mut cmd = app.update(event, &mut model);
        cmd.expect_account().expect_render();
        let event = cmd.expect_one_event();
        assert_eq!(
            event,
            Event::Internal(InternalEvent::UserChanged(Some("alice".to_string())))
        );

        // The host reads the count of the new user.
        let mut cmd = app.update(event, &mut model);
        assert_eq!(app.view(&model).count, None);
        let event = cmd
            .resolve_kv_get(|op| {
                assert_eq!(
                    op,
                    &GetValue {
                        key: "count/alice".to_string()
                    }
                );
                bytes("5")
            })
            .expect_one_event();
        app.update(event, &mut model).expect_only_render();

        let view = app.view(&model);
        assert_eq!(view.account.user.as_deref(), Some("alice"));
        assert_eq!(view.count.as_deref(), Some("5"));
    }

    #[test]
    fn start_with_no_saved_user_loads_no_count() {
        let app = App::default();
        let mut model = Model::default();

        let mut cmd = app.update(Event::Start, &mut model);
        cmd.expect_account().expect_render();
        let mut request = cmd.expect_only_account().expect_kv_get();
        request.resolve(ValueResult::Ok(Value::None)).unwrap();
        let event = cmd.expect_one_event();

        let mut cmd = app.update(event, &mut model);
        cmd.expect_only_account().expect_render();
        assert_eq!(app.view(&model).count, None);
    }

    #[test]
    fn a_new_user_starts_at_zero() {
        let app = App::default();
        let mut model = Model::default();
        let _ = app.update(
            Event::Account(account::Event::UserName("bob".to_string())),
            &mut model,
        );

        let mut cmd = app.update(Event::Account(account::Event::SignIn), &mut model);
        cmd.expect_account().expect_render();
        cmd.expect_account().expect_kv_set();
        let event = cmd.expect_one_event();
        assert_eq!(
            event,
            Event::Internal(InternalEvent::UserChanged(Some("bob".to_string())))
        );

        let mut cmd = app.update(event, &mut model);
        let event = cmd
            .resolve_kv_get(|_| ValueResult::Ok(Value::None))
            .expect_one_event();
        app.update(event, &mut model).expect_only_render();

        assert_eq!(app.view(&model).count.as_deref(), Some("0"));
    }

    #[test]
    fn increment_saves_the_count() {
        let app = App::default();
        let mut model = signed_in(&app, "alice", "5");

        let mut cmd = app.update(Event::Increment, &mut model);

        cmd.expect_render();
        let event = cmd
            .resolve_kv_set(|op| {
                assert_eq!(op.key, "count/alice");
                assert_eq!(op.value, b"6");
                ValueResult::Ok(Value::None)
            })
            .expect_one_event();
        app.update(event, &mut model).expect_done();
        assert_eq!(app.view(&model).count.as_deref(), Some("6"));
    }

    #[test]
    fn decrement_saves_the_count() {
        let app = App::default();
        let mut model = signed_in(&app, "alice", "5");

        let mut cmd = app.update(Event::Decrement, &mut model);

        cmd.expect_render();
        cmd.expect_only_kv_set_with(|op| {
            assert_eq!(op.key, "count/alice");
            assert_eq!(op.value, b"4");
        });
        assert_eq!(app.view(&model).count.as_deref(), Some("4"));
    }

    #[test]
    fn increment_when_signed_out_does_nothing() {
        let app = App::default();
        let mut model = Model::default();

        app.update(Event::Increment, &mut model).expect_done();

        assert_eq!(app.view(&model).count, None);
    }

    #[test]
    fn increment_while_the_count_loads_does_nothing() {
        let app = App::default();
        let mut model = Model::default();
        let _ = app.update(
            Event::Account(account::Event::UserName("bob".to_string())),
            &mut model,
        );
        // The sign in starts the read of the count, which is not answered.
        let event = app
            .update(Event::Account(account::Event::SignIn), &mut model)
            .expect_event();
        let _ = app.update(event, &mut model);

        app.update(Event::Increment, &mut model).expect_done();

        assert_eq!(app.view(&model).count, None);
    }

    #[test]
    fn sign_out_clears_the_count() {
        let app = App::default();
        let mut model = signed_in(&app, "alice", "5");

        let mut cmd = app.update(Event::Account(account::Event::SignOut), &mut model);

        // The package renders, deletes the saved user and sends `SignedOut`,
        // which the host translates.
        cmd.expect_account().expect_render();
        cmd.expect_account().expect_kv_delete();
        let event = cmd.expect_one_event();
        assert_eq!(event, Event::Internal(InternalEvent::UserChanged(None)));

        app.update(event, &mut model).expect_only_render();
        let view = app.view(&model);
        assert_eq!(view.account.user, None);
        assert_eq!(view.count, None);
    }

    #[test]
    fn a_late_count_for_a_signed_out_user_is_ignored() {
        let app = App::default();
        let mut model = signed_in(&app, "alice", "5");
        sign_out(&app, &mut model);

        let late = Event::Internal(InternalEvent::CountLoaded {
            user: "alice".to_string(),
            result: Ok(Some(b"5".to_vec())),
        });
        app.update(late, &mut model).expect_done();

        assert_eq!(app.view(&model).count, None);
    }

    #[test]
    fn a_user_change_loads_the_count_of_the_new_user() {
        let app = App::default();
        let mut model = Model::default();

        let mut cmd = app.update(
            Event::Internal(InternalEvent::UserChanged(Some("carol".to_string()))),
            &mut model,
        );

        assert_eq!(app.view(&model).count, None);
        let event = cmd
            .resolve_kv_get(|op| {
                assert_eq!(op.key, "count/carol");
                bytes("2")
            })
            .expect_one_event();
        app.update(event, &mut model).expect_only_render();
        assert_eq!(app.view(&model).count.as_deref(), Some("2"));
    }

    #[test]
    fn a_user_change_to_no_user_clears_the_count() {
        let app = App::default();
        let mut model = signed_in(&app, "alice", "5");

        app.update(
            Event::Internal(InternalEvent::UserChanged(None)),
            &mut model,
        )
        .expect_only_render();

        assert_eq!(app.view(&model).count, None);
        app.update(Event::Increment, &mut model).expect_done();
    }
}
