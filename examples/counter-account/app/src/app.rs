//! A counter for each user. The host app nests the `account` package, which
//! signs the user in and out.
//!
//! The host gives the package its events and its part of the model. The host
//! reads the package's model to learn when a user signs in or out. It compares
//! [`account::Model::user`] before and after each event of the package.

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

    // Events local to the core. The shell never sends them.
    /// The key-value store answered the read of the count of `user`.
    #[serde(skip)]
    #[facet(skip)]
    CountLoaded {
        user: String,
        #[facet(opaque)]
        result: DataResult,
    },
    /// The key-value store answered a write of the count.
    #[serde(skip)]
    #[facet(skip)]
    CountSaved(#[facet(opaque)] DataResult),
}

/// The state of the host.
#[derive(Default, Debug)]
pub struct Model {
    account: account::Model,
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
    #[effect(nested)]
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
            Event::CountLoaded { user, result } => {
                // A late answer for a user who signed out changes nothing.
                if model.account.user() != Some(user.as_str()) {
                    return Command::done();
                }
                model.count = Some(parse_count(result));
                render()
            }
            Event::Increment => change_count(model, 1),
            Event::Decrement => change_count(model, -1),
            // The host does not tell the user about a write that fails.
            Event::CountSaved(_) => Command::done(),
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
    /// Gives `event` to the account package. If the signed-in user changes,
    /// loads the count of the new user, or clears the count after a sign out.
    fn update_account(&self, event: account::Event, model: &mut Model) -> Command<Effect, Event> {
        use crux_core::App as _;

        let before = model.account.user().map(ToOwned::to_owned);
        let command = self
            .account
            .update(event, &mut model.account)
            .map_event(Event::Account)
            .map_effect(Effect::Account);

        match model.account.user() {
            after if after == before.as_deref() => command,
            Some(user) => {
                model.count = None;
                let user = user.to_owned();
                let load = KeyValue::get(count_key(&user))
                    .then_send(move |result| Event::CountLoaded { user, result });
                command.and(load)
            }
            None => {
                model.count = None;
                command.and(render())
            }
        }
    }
}

/// Adds `delta` to the count and saves it. Does nothing if no user is signed
/// in, or while the host loads the count.
fn change_count(model: &mut Model, delta: isize) -> Command<Effect, Event> {
    let (Some(user), Some(count)) = (model.account.user(), model.count.as_mut()) else {
        return Command::done();
    };
    *count = count.saturating_add(delta);
    let save =
        KeyValue::set(count_key(user), count.to_string().into_bytes()).then_send(Event::CountSaved);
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
        let event = cmd.resolve_kv_get(|_| bytes(count)).expect_one_event();
        app.update(event, &mut model).expect_only_render();

        model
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
            Event::Account(account::Event::UserLoaded(Ok(Some(b"alice".to_vec()))))
        );

        // The package renders, and the host reads the count of the new user.
        let mut cmd = app.update(event, &mut model);
        cmd.expect_account().expect_render();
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
        let _ = app.update(Event::Account(account::Event::SignIn), &mut model);

        app.update(Event::Increment, &mut model).expect_done();

        assert_eq!(app.view(&model).count, None);
    }

    #[test]
    fn sign_out_clears_the_count() {
        let app = App::default();
        let mut model = signed_in(&app, "alice", "5");

        let mut cmd = app.update(Event::Account(account::Event::SignOut), &mut model);

        cmd.expect_account().expect_render();
        cmd.expect_account().expect_kv_delete();
        cmd.expect_render();
        let view = app.view(&model);
        assert_eq!(view.account.user, None);
        assert_eq!(view.count, None);
    }

    #[test]
    fn a_late_count_for_a_signed_out_user_is_ignored() {
        let app = App::default();
        let mut model = signed_in(&app, "alice", "5");
        let _ = app.update(Event::Account(account::Event::SignOut), &mut model);

        let late = Event::CountLoaded {
            user: "alice".to_string(),
            result: Ok(Some(b"5".to_vec())),
        };
        app.update(late, &mut model).expect_done();

        assert_eq!(app.view(&model).count, None);
    }
}
