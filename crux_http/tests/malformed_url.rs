#![allow(clippy::redundant_pub_crate)]
#![allow(deprecated)]
mod shared {
    use crux_core::{Command, macros::effect};
    use crux_http::{command::Http, protocol::HttpRequest};
    use serde::{Deserialize, Serialize};

    #[derive(Default)]
    pub(crate) struct App;

    #[derive(Serialize, Deserialize)]
    pub enum Event {
        BadGet,
        BadPost,
        BadGetJson,
        BadGetForm,
        BadQuery,
        GoodGet,
        #[serde(skip)]
        Done(crux_http::Result<crux_http::Response<Vec<u8>>>),
    }

    #[derive(Default, Serialize, Deserialize)]
    pub struct Model {
        pub error: Option<String>,
    }

    #[derive(Default, Serialize, Deserialize)]
    pub struct ViewModel;

    impl crux_core::App for App {
        type Event = Event;
        type Model = Model;
        type ViewModel = ViewModel;
        type Effect = Effect;

        fn update(&self, event: Event, model: &mut Model) -> Command<Effect, Event> {
            match event {
                Event::BadGet => Http::get("not a url")
                    .header("x-test", "1")
                    .content_type(crux_http::mime::TEXT_PLAIN)
                    .body("ignored")
                    .query(&[("a", "b")])
                    .expect("query serializes")
                    .build()
                    .then_send(Event::Done),
                Event::BadPost => Http::post("://bad")
                    .body_json(&serde_json::json!({"a": 1}))
                    .expect("body serializes")
                    .body_form(&[("a", "b")])
                    .expect("form serializes")
                    .build()
                    .then_send(Event::Done),
                Event::BadGetJson => Http::get("http://[invalid").build().then_send(Event::Done),
                Event::BadGetForm => {
                    let form = std::collections::HashMap::from([("a", "b")]);
                    Http::put("not a url")
                        .body_form(&form)
                        .expect("form serializes")
                        .build()
                        .then_send(Event::Done)
                }
                Event::BadQuery => Http::delete("not a url")
                    .query(&[("a", "b")])
                    .expect("query serializes")
                    .build()
                    .then_send(Event::Done),
                Event::GoodGet => Http::get("https://example.com/ok")
                    .build()
                    .then_send(Event::Done),
                Event::Done(result) => {
                    model.error = result.err().map(|e| e.to_string());
                    Command::done()
                }
            }
        }

        fn view(&self, _model: &Model) -> ViewModel {
            ViewModel
        }
    }

    #[effect]
    pub enum Effect {
        Http(HttpRequest),
    }
}

mod tests {
    use super::shared::{App, Effect, Event, Model};
    use crux_core::testing::AppTester;
    use crux_http::{HttpError, protocol::HttpRequest};

    #[test]
    fn malformed_urls_resolve_to_url_error_without_request_effect() {
        let app = AppTester::<App>::default();

        for event in [
            Event::BadGet,
            Event::BadPost,
            Event::BadGetJson,
            Event::BadGetForm,
            Event::BadQuery,
        ] {
            let mut model = Model::default();
            let update = app.update(event, &mut model);
            assert!(
                update.effects.is_empty(),
                "malformed URL must not ask the shell for an HTTP request"
            );
            let done = update.expect_one_event();
            assert!(
                matches!(done, Event::Done(Err(HttpError::Url(_)))),
                "malformed URL must resolve to HttpError::Url"
            );

            app.update(done, &mut model).assert_empty();
            let error = model.error.as_deref().expect("error recorded");
            assert!(
                error.contains("URL parse error"),
                "unexpected error: {error}"
            );
        }
    }

    #[test]
    fn valid_url_still_requests_an_effect() {
        let app = AppTester::<App>::default();
        let mut model = Model::default();

        let update = app.update(Event::GoodGet, &mut model);
        assert!(update.events.is_empty());
        let effect = update.expect_one_effect();
        let Effect::Http(request) = effect;
        assert_eq!(
            request.operation,
            HttpRequest::get("https://example.com/ok").build()
        );
    }
}
