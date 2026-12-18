//! What the capability puts on the wire, asserted against the protocol builders.
//!
//! These builders are how a test names the request it expects, so the two sides
//! have to agree exactly — a difference in headers alone is both easy to introduce
//! and confusing to debug.

mod shared {
    use crux_core::{macros::effect, render::RenderOperation};
    use crux_http::protocol::HttpRequest;

    #[effect]
    pub enum Effect {
        Http(HttpRequest),
        Render(RenderOperation),
    }

    /// The command has to be bound to *some* event. Only the test for a request that fails reads it.
    pub enum Event {
        Done(crux_http::Result<crux_http::Response<Vec<u8>>>),
    }
}

use crux_core::Command;
use crux_http::{HttpError, command::Http, protocol::HttpRequest};
use shared::{Effect, Event};

const URL: &str = "https://example.com/posts";

/// The request a `POST` with a JSON body actually produces.
fn posted(body: &serde_json::Value) -> HttpRequest {
    let mut cmd: Command<Effect, Event> = Http::post(URL)
        .body_json(body)
        .expect("the body serialises")
        .build()
        .then_send(Event::Done);

    cmd.effects()
        .next()
        .expect("an HTTP request")
        .expect_http()
        .operation
}

#[test]
fn body_json_mirrors_the_request_the_capability_builds() {
    // `HttpRequestBuilder::body_json` exists so an expected value can be written
    // in one line and still match: the capability's `body_json` sets the mime, so
    // `json` alone would differ by the `content-type` header and nothing else.
    let body = serde_json::json!({ "title": "New Post", "body": "Hello!" });

    assert_eq!(
        posted(&body),
        HttpRequest::post(URL).body_json(&body).build()
    );
}

#[test]
fn json_sets_only_the_body() {
    // The protocol builders stay dumb on purpose — they must be able to express a
    // JSON body with no `content-type` — so `json` is *not* a mirror.
    let body = serde_json::json!({ "title": "New Post" });
    let expected = HttpRequest::post(URL).json(&body).build();

    assert_eq!(expected.headers, []);
    assert_eq!(
        expected.body,
        serde_json::to_vec(&body).expect("serialisable")
    );
    assert_ne!(
        posted(&body),
        expected,
        "differs by the content-type header"
    );
}

#[test]
fn header_with_a_non_ascii_value_fails_the_request() {
    // The builder accepts bytes above 0x7F. RFC 9110 recommends that a sender uses
    // only visible ASCII, SP and HTAB, and the HTTP clients in the shells reject other
    // bytes or send them in a different encoding. So the request fails, and the shell
    // doesn't receive it.
    let mut cmd: Command<Effect, Event> = Http::get(URL)
        .header("content-disposition", "attachment; filename=\"résumé.pdf\"")
        .build()
        .then_send(Event::Done);

    assert!(
        cmd.effects().next().is_none(),
        "the shell must not receive the request"
    );

    let Event::Done(result) = cmd.events().next().expect("an event with the error");
    let error = result.expect_err("a value that is not ASCII must fail the request");
    let HttpError::InvalidHeaderValue(message) = &error else {
        panic!("expected InvalidHeaderValue, got {error:?}");
    };
    assert!(
        message.contains("`content-disposition`"),
        "the error must name the header"
    );
}

#[test]
fn header_with_a_control_character_fails_the_request() {
    // `header` doesn't panic. A header value often comes from data, so the app gets
    // an error that it can handle.
    let mut cmd: Command<Effect, Event> = Http::get(URL)
        .header("x-bad", "line\nbreak")
        .header("x-trace-id", "abc123")
        .build()
        .then_send(Event::Done);

    assert!(
        cmd.effects().next().is_none(),
        "the shell must not receive the request"
    );

    let Event::Done(result) = cmd.events().next().expect("an event with the error");
    let error = result.expect_err("a control character must fail the request");
    assert_eq!(
        error,
        HttpError::InvalidHeaderValue(
            "`x-bad` has a byte that is not visible ASCII, space or horizontal tab".to_string()
        )
    );
}
