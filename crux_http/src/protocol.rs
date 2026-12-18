//! The protocol for communicating with the shell
//!
//! Crux capabilities don't interface with the outside world themselves, they carry
//! out all their operations by exchanging messages with the platform specific shell.
//! This module defines the protocol for `crux_http` to communicate with the shell.

use async_trait::async_trait;
use derive_builder::Builder;
use facet_generate_attrs as typegen;
use serde::{Deserialize, Serialize};

use crate::{HttpError, Request, Result};

#[derive(facet::Facet, Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
#[facet(typegen::namespace = "crux_http")]
pub struct HttpHeader {
    pub name: String,
    pub value: String,
}

/// A raw HTTP request, as sent to the shell over the protocol boundary.
///
/// The shell answers with an [`HttpResult`]. `Ok` carries every response that
/// arrives, whatever its status, so a 4xx or 5xx status is `Ok`. `Err` means
/// that no response arrived, and carries an [`HttpError`]:
///
/// - `Url` if the URL does not parse
/// - `Timeout` if the request timed out
/// - `Io`, with a description of the failure, for every other failure
///
/// The core builds `url` with `url::Url`, so it is absolute.
///
/// # No header validation
///
/// All fields are plain strings. Header names and values are carried as-is with no
/// validation against the HTTP specification. This is intentional: `HttpRequest` is a
/// cross-language data carrier deserialised by Swift, Kotlin, and TypeScript shells;
/// Rust's `http`-crate validation rules cannot be enforced on the other side of that
/// boundary.
///
/// **Shell authors must not assume that header names or values are well-formed.**
/// Pass them to your underlying HTTP client as-is — it will apply its own rules.
///
/// For the ergonomic Rust-side builder that *does* validate header values (and panics
/// on invalid input), see [`crate::command::RequestBuilder`]. A request from that
/// builder has only header values with visible ASCII, SP and HTAB. If a value has other
/// bytes, the request fails with [`HttpError::InvalidHeaderValue`] in the core, and the
/// shell doesn't receive it.
#[derive(facet::Facet, Serialize, Deserialize, Default, Clone, PartialEq, Eq, Builder)]
#[builder(
    custom_constructor,
    build_fn(private, name = "fallible_build"),
    setter(into)
)]
#[facet(typegen::namespace = "crux_http")]
pub struct HttpRequest {
    pub method: String,
    pub url: String,
    #[builder(setter(custom))]
    pub headers: Vec<HttpHeader>,
    #[serde(with = "serde_bytes")]
    #[facet(typegen::bytes)]
    pub body: Vec<u8>,
}

impl std::fmt::Debug for HttpRequest {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let body_repr = std::str::from_utf8(&self.body).map_or_else(
            |_| format!("<binary data - {} bytes>", self.body.len()),
            |s| {
                if s.len() < 50 {
                    format!("\"{s}\"")
                } else {
                    format!("\"{}\"...", s.chars().take(50).collect::<String>())
                }
            },
        );
        let mut builder = f.debug_struct("HttpRequest");
        builder
            .field("method", &self.method)
            .field("url", &self.url);
        if !self.headers.is_empty() {
            builder.field("headers", &self.headers);
        }
        builder.field("body", &format_args!("{body_repr}")).finish()
    }
}

macro_rules! http_method {
    ($name:ident, $method:expr) => {
        pub fn $name(url: impl Into<String>) -> HttpRequestBuilder {
            HttpRequestBuilder {
                method: Some($method.to_string()),
                url: Some(url.into()),
                headers: Some(vec![]),
                body: Some(vec![]),
            }
        }
    };
}

impl HttpRequest {
    http_method!(get, "GET");
    http_method!(put, "PUT");
    http_method!(delete, "DELETE");
    http_method!(post, "POST");
    http_method!(patch, "PATCH");
    http_method!(head, "HEAD");
    http_method!(options, "OPTIONS");
}

impl HttpRequestBuilder {
    /// Appends a header to the request.
    ///
    /// Both `name` and `value` are accepted as plain strings with **no validation**.
    /// `HttpRequestBuilder` constructs protocol-layer values (primarily for tests),
    /// not validated HTTP requests, so arbitrary strings — including deliberately
    /// malformed ones — are allowed.
    ///
    /// For validated header setting in app code, use
    /// [`crate::command::RequestBuilder::header`], which panics on invalid values.
    pub fn header(&mut self, name: impl Into<String>, value: impl Into<String>) -> &mut Self {
        self.headers.get_or_insert_with(Vec::new).push(HttpHeader {
            name: name.into(),
            value: value.into(),
        });
        self
    }

    /// Sets the query parameters of the request to the given value.
    ///
    /// # Errors
    /// Returns an [`HttpError`] if the serialization fails.
    pub fn query(&mut self, query: &impl Serialize) -> Result<&mut Self> {
        if let Some(url) = &mut self.url {
            if url.contains('?') {
                url.push('&');
            } else {
                url.push('?');
            }
            url.push_str(&serde_qs::to_string(query)?);
        }

        Ok(self)
    }

    /// Sets the body of the request to the JSON representation of the given value.
    ///
    /// Sets **only** the body. To build the request a capability call produces —
    /// body *and* `content-type` — use [`body_json`](Self::body_json).
    ///
    /// # Panics
    /// Panics if the serialization fails.
    pub fn json(&mut self, body: impl serde::Serialize) -> &mut Self {
        self.body = Some(serde_json::to_vec(&body).unwrap());
        self
    }

    /// Sets the body to the JSON representation of `body` **and** sets
    /// `content-type: application/json`, mirroring
    /// [`crate::command::RequestBuilder::body_json`].
    ///
    /// This is what you want when asserting on a request an app actually made,
    /// where spelling the header out by hand is easy to forget:
    ///
    /// ```rust
    /// # use crux_http::protocol::HttpRequest;
    /// let body = serde_json::json!({ "title": "New Post" });
    ///
    /// assert_eq!(
    ///     HttpRequest::post("https://example.com/posts")
    ///         .body_json(&body)
    ///         .build(),
    ///     HttpRequest::post("https://example.com/posts")
    ///         .header("content-type", "application/json")
    ///         .json(&body)
    ///         .build(),
    /// );
    /// ```
    ///
    /// [`json`](Self::json) deliberately does not set the header — these builders
    /// construct protocol-layer values, so they must stay able to express a JSON
    /// body with no `content-type`, or a malformed one. But because the capability
    /// side sets the mime (via `Body::from_json`), mirroring a real request with
    /// `json` alone fails on a header-only difference. Hence this method.
    ///
    /// # Panics
    /// Panics if the serialization fails.
    pub fn body_json(&mut self, body: impl serde::Serialize) -> &mut Self {
        self.json(body).header(
            http::header::CONTENT_TYPE.as_str(),
            mime::APPLICATION_JSON.as_ref(),
        )
    }

    /// Builds the request.
    ///
    /// # Panics
    /// Panics if any required fields are missing.
    #[must_use]
    pub fn build(&self) -> HttpRequest {
        self.fallible_build()
            .expect("All required fields were initialized")
    }
}

#[derive(facet::Facet, Serialize, Deserialize, Default, Clone, Debug, PartialEq, Eq, Builder)]
#[builder(
    custom_constructor,
    build_fn(private, name = "fallible_build"),
    setter(into)
)]
#[facet(typegen::namespace = "crux_http")]
pub struct HttpResponse {
    pub status: u16, // FIXME this probably should be a giant enum instead.
    #[builder(setter(custom))]
    pub headers: Vec<HttpHeader>,
    #[serde(with = "serde_bytes")]
    #[facet(typegen::bytes)]
    pub body: Vec<u8>,
}

impl HttpResponse {
    #[must_use]
    #[allow(clippy::missing_const_for_fn)]
    pub fn status(status: u16) -> HttpResponseBuilder {
        HttpResponseBuilder {
            status: Some(status),
            headers: Some(vec![]),
            body: Some(vec![]),
        }
    }
    #[must_use]
    pub fn ok() -> HttpResponseBuilder {
        Self::status(200)
    }
}

impl HttpResponseBuilder {
    pub fn header(&mut self, name: impl Into<String>, value: impl Into<String>) -> &mut Self {
        self.headers.get_or_insert_with(Vec::new).push(HttpHeader {
            name: name.into(),
            value: value.into(),
        });
        self
    }

    /// Sets the body of the response to the given JSON.
    ///
    /// # Panics
    /// If the JSON serialization fails.
    pub fn json(&mut self, body: impl serde::Serialize) -> &mut Self {
        self.body = Some(serde_json::to_vec(&body).unwrap());
        self
    }

    /// Builds the response.
    ///
    /// # Panics
    /// If a required field has not been initialized.
    #[must_use]
    pub fn build(&self) -> HttpResponse {
        self.fallible_build()
            .expect("All required fields were initialized")
    }
}

/// The result of an HTTP request, as returned by the shell over the protocol boundary.
///
/// # Status codes are not errors
///
/// Any completed HTTP exchange — including responses with 4xx or 5xx status codes — is
/// returned as [`HttpResult::Ok`]. Only *transport-level* failures (the shell could not
/// reach the server at all) produce [`HttpResult::Err`].
///
/// To act on an error status, inspect [`HttpResponse::status`]:
///
/// ```
/// # use crux_http::protocol::{HttpResult, HttpResponse};
/// # use crux_http::HttpError;
/// # fn handle(result: HttpResult) {
/// match result {
///     HttpResult::Ok(response) if response.status == 200 => { /* success */ }
///     HttpResult::Ok(response) if response.status == 404 => { /* not found */ }
///     HttpResult::Ok(response) if response.status >= 500 => { /* server error */ }
///     HttpResult::Ok(_) => { /* other status */ }
///     HttpResult::Err(e) => { /* transport failure: bad URL, IO error, or timeout */ }
/// }
/// # }
/// ```
#[derive(facet::Facet, Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
#[repr(C)]
#[facet(typegen::namespace = "crux_http")]
pub enum HttpResult {
    /// The shell completed the HTTP exchange. The response may carry any status code,
    /// including 4xx and 5xx — inspect [`HttpResponse::status`] to distinguish them.
    Ok(HttpResponse),
    /// The shell could not complete the HTTP exchange due to a transport-level failure.
    /// See [`HttpError`] for the possible causes.
    Err(HttpError),
}

impl From<Result<HttpResponse>> for HttpResult {
    fn from(result: Result<HttpResponse>) -> Self {
        match result {
            Ok(response) => Self::Ok(response),
            Err(err) => Self::Err(err),
        }
    }
}

impl crux_core::capability::Operation for HttpRequest {
    type Output = HttpResult;

    const KIND: Option<crux_core::OperationKind> = Some(crux_core::OperationKind::Request);
}

/// An `HttpRequest` is answered exactly once, with an [`HttpResult`].
impl crux_core::operation::Request for HttpRequest {}

#[async_trait]
pub(crate) trait EffectSender {
    async fn send(&self, effect: HttpRequest) -> HttpResult;
}

pub(crate) trait ProtocolRequestBuilder {
    fn into_protocol_request(self) -> Result<HttpRequest>;
}

impl ProtocolRequestBuilder for Request {
    fn into_protocol_request(mut self) -> Result<HttpRequest> {
        let body = self.take_body().into_bytes();

        Ok(HttpRequest {
            method: self.method().to_string(),
            url: self.url().to_string(),
            headers: self
                .iter()
                .map(|(name, value)| {
                    // RFC 9110 (section 5.5) recommends that a sender uses only visible
                    // ASCII, SP and HTAB in a field value. The HTTP clients in the shells
                    // reject other bytes (`OkHttp`) or send them in a different encoding
                    // (fetch). `to_str` accepts only those bytes, so the request fails if
                    // a value has a different byte.
                    let value = value.to_str().map_err(|_| {
                        HttpError::InvalidHeaderValue(format!(
                            "`{name}` has a byte that is not visible ASCII, space or horizontal tab"
                        ))
                    })?;
                    Ok(HttpHeader {
                        name: name.to_string(),
                        value: value.to_string(),
                    })
                })
                .collect::<Result<_>>()?,
            body,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde::{Deserialize, Serialize};

    #[test]
    fn test_http_request_get() {
        let req = HttpRequest::get("https://example.com").build();

        insta::assert_debug_snapshot!(req, @r#"
        HttpRequest {
            method: "GET",
            url: "https://example.com",
            body: "",
        }
        "#);
    }

    #[test]
    fn test_http_request_get_with_fields() {
        let req = HttpRequest::get("https://example.com")
            .header("foo", "bar")
            .body("123")
            .build();

        insta::assert_debug_snapshot!(req, @r#"
        HttpRequest {
            method: "GET",
            url: "https://example.com",
            headers: [
                HttpHeader {
                    name: "foo",
                    value: "bar",
                },
            ],
            body: "123",
        }
        "#);
    }

    #[test]
    fn test_http_response_status() {
        let req = HttpResponse::status(302).build();

        insta::assert_debug_snapshot!(req, @"
        HttpResponse {
            status: 302,
            headers: [],
            body: [],
        }
        ");
    }

    #[test]
    fn test_http_response_status_with_fields() {
        let req = HttpResponse::status(302)
            .header("foo", "bar")
            .body("hey")
            .build();

        insta::assert_debug_snapshot!(req, @r#"
        HttpResponse {
            status: 302,
            headers: [
                HttpHeader {
                    name: "foo",
                    value: "bar",
                },
            ],
            body: [
                104,
                101,
                121,
            ],
        }
        "#);
    }

    #[test]
    fn test_http_request_debug_repr() {
        {
            // small
            let req = HttpRequest::post("http://example.com")
                .header("foo", "bar")
                .body("hello world!")
                .build();
            let repr = format!("{req:?}");
            assert_eq!(
                repr,
                r#"HttpRequest { method: "POST", url: "http://example.com", headers: [HttpHeader { name: "foo", value: "bar" }], body: "hello world!" }"#
            );
        }

        {
            // big
            let req = HttpRequest::post("http://example.com")
                // we check that we handle unicode boundaries correctly
                .body("abcdefghijklmnopqrstuvwxyz abcdefghijklmnopqrstu😀😀😀😀😀😀")
                .build();
            let repr = format!("{req:?}");
            assert_eq!(
                repr,
                r#"HttpRequest { method: "POST", url: "http://example.com", body: "abcdefghijklmnopqrstuvwxyz abcdefghijklmnopqrstu😀😀"... }"#
            );
        }

        {
            // binary
            let req = HttpRequest::post("http://example.com")
                .body(vec![255, 254, 253, 252])
                .build();
            let repr = format!("{req:?}");
            assert_eq!(
                repr,
                r#"HttpRequest { method: "POST", url: "http://example.com", body: <binary data - 4 bytes> }"#
            );
        }
    }

    #[test]
    fn test_http_request_query() {
        #[derive(Serialize, Deserialize)]
        struct QueryParams {
            page: u32,
            limit: u32,
            search: String,
        }

        let query = QueryParams {
            page: 2,
            limit: 10,
            search: "test".to_string(),
        };

        let mut builder = HttpRequestBuilder {
            method: Some("GET".to_string()),
            url: Some("https://example.com".to_string()),
            headers: Some(vec![HttpHeader {
                name: "foo".to_string(),
                value: "bar".to_string(),
            }]),
            body: Some(vec![]),
        };

        builder
            .query(&query)
            .expect("should serialize query params");
        let req = builder.build();

        insta::assert_debug_snapshot!(req, @r#"
        HttpRequest {
            method: "GET",
            url: "https://example.com?page=2&limit=10&search=test",
            headers: [
                HttpHeader {
                    name: "foo",
                    value: "bar",
                },
            ],
            body: "",
        }
        "#);
    }

    #[test]
    fn test_http_request_query_with_special_chars() {
        #[derive(Serialize, Deserialize)]
        struct QueryParams {
            allowed: String,
            disallowed: String,
            delimiters: String,
            alpha_numeric_and_space: String,
        }

        let query = QueryParams {
            // allowed chars (RFC 3986)
            allowed: ";/?:@$,-.!~*'()".to_string(),
            // disallowed chars (RFC 3986)
            disallowed: "#".to_string(),
            // delimiters in key value pairs, need encoding
            delimiters: "&=+".to_string(),
            // not RFC 3986 Compliant (space should be %20 not +)
            // but "+" is very common so we allow it
            alpha_numeric_and_space: "ABC abc 123".to_string(),
        };

        let mut builder = HttpRequestBuilder {
            method: Some("GET".to_string()),
            url: Some("https://example.com".to_string()),
            headers: Some(vec![]),
            body: Some(vec![]),
        };

        builder
            .query(&query)
            .expect("should serialize query params with special chars");
        let req = builder.build();

        insta::assert_debug_snapshot!(req, @r#"
        HttpRequest {
            method: "GET",
            url: "https://example.com?allowed=;/?:@$,-.!~*'()&disallowed=%23&delimiters=%26%3D%2B&alpha_numeric_and_space=ABC+abc+123",
            body: "",
        }
        "#);
    }

    #[test]
    fn test_http_request_query_with_empty_values() {
        #[derive(Serialize, Deserialize)]
        struct QueryParams {
            empty: String,
            none: Option<String>,
        }

        let query = QueryParams {
            empty: String::new(),
            none: None,
        };

        let mut builder = HttpRequestBuilder {
            method: Some("GET".to_string()),
            url: Some("https://example.com".to_string()),
            headers: Some(vec![]),
            body: Some(vec![]),
        };

        builder
            .query(&query)
            .expect("should serialize query params with empty values");
        let req = builder.build();

        insta::assert_debug_snapshot!(req, @r#"
        HttpRequest {
            method: "GET",
            url: "https://example.com?empty=&none",
            body: "",
        }
        "#);
    }

    #[test]
    fn test_http_request_query_with_url_with_existing_query_params() {
        #[derive(Serialize, Deserialize)]
        struct QueryParams {
            name: String,
            email: String,
        }

        let query = QueryParams {
            name: "John Doe".to_string(),
            email: "john@example.com".to_string(),
        };

        let mut builder = HttpRequestBuilder {
            method: Some("GET".to_string()),
            url: Some("https://example.com?foo=bar".to_string()),
            headers: Some(vec![]),
            body: Some(vec![]),
        };

        builder
            .query(&query)
            .expect("should serialize query params");
        let req = builder.build();

        insta::assert_debug_snapshot!(req, @r#"
        HttpRequest {
            method: "GET",
            url: "https://example.com?foo=bar&name=John+Doe&email=john@example.com",
            body: "",
        }
        "#);
    }

    #[test]
    fn into_protocol_request_is_synchronous_and_carries_body() {
        use crate::{Request, Url, protocol::ProtocolRequestBuilder};
        use http::Method;

        let mut req = Request::new(Method::POST, Url::parse("https://example.com").unwrap());
        req.body_json(&serde_json::json!({"x": 1})).unwrap();

        // into_protocol_request is now a plain (sync) fn — no .await needed.
        let http_req = req.into_protocol_request().expect("must not fail");

        assert_eq!(http_req.method, "POST");
        assert_eq!(http_req.url, "https://example.com/");
        assert!(!http_req.body.is_empty(), "body must be present");

        // Content-Type header must be present in the serialised headers.
        let has_content_type = http_req.headers.iter().any(|h| {
            h.name.to_lowercase() == "content-type" && h.value.contains("application/json")
        });
        assert!(
            has_content_type,
            "Content-Type: application/json header expected"
        );
    }

    /// Round-trip: `http::Request<Body>` → `crux_http::Request` → `HttpRequest`
    #[test]
    fn http_request_body_round_trip_to_protocol() {
        use crate::{Body, Request, protocol::ProtocolRequestBuilder};

        let http_req = http::Request::builder()
            .method(http::Method::POST)
            .uri("https://api.example.com/items")
            .header("content-type", "application/json")
            .body(Body::from_json(&serde_json::json!({"name": "widget"})).unwrap())
            .unwrap();

        let req: Request = http_req.into();
        let protocol_req = req.into_protocol_request().expect("should convert");

        assert_eq!(protocol_req.method, "POST");
        assert_eq!(protocol_req.url, "https://api.example.com/items");
        assert!(!protocol_req.body.is_empty(), "body bytes must be present");
        assert!(
            protocol_req.headers.iter().any(|h| {
                h.name.to_lowercase() == "content-type" && h.value.contains("application/json")
            }),
            "Content-Type: application/json must be in headers"
        );
        // Deserialise the body back to confirm bytes are correct.
        let parsed: serde_json::Value = serde_json::from_slice(&protocol_req.body).unwrap();
        assert_eq!(parsed["name"], "widget");
    }

    fn request_with_header(name: &'static str, value: &[u8]) -> Request {
        use crate::Url;
        use http::{HeaderValue, Method};

        let mut req = Request::new(Method::GET, Url::parse("https://example.com").unwrap());
        req.insert_header("x-trace-id", HeaderValue::from_static("abc123"));
        req.insert_header(name, HeaderValue::from_bytes(value).unwrap());
        req
    }

    #[test]
    fn a_utf8_header_value_fails_the_protocol_request() {
        // The builders accept UTF-8 bytes above 0x7F, but the core doesn't send them.
        let req = request_with_header(
            "content-disposition",
            "attachment; filename=\"résumé.pdf\"".as_bytes(),
        );

        let error = req
            .into_protocol_request()
            .expect_err("a value that is not ASCII must fail the request");

        assert_eq!(
            error,
            HttpError::InvalidHeaderValue(
                "`content-disposition` has a byte that is not visible ASCII, space or \
                 horizontal tab"
                    .to_string()
            )
        );
    }

    #[test]
    fn an_opaque_header_value_fails_the_protocol_request() {
        // Bytes above 0x7F that are not UTF-8. Middleware can set a value like this
        // with `HeaderValue::from_bytes`.
        let req = request_with_header("x-opaque", b"\x80binary\xff");

        let error = req
            .into_protocol_request()
            .expect_err("opaque bytes must fail the request");

        let HttpError::InvalidHeaderValue(message) = &error else {
            panic!("expected InvalidHeaderValue, got {error:?}");
        };
        assert!(
            message.contains("`x-opaque`"),
            "the error must name the header"
        );
    }

    #[test]
    fn a_header_value_with_space_and_tab_goes_to_the_shell() {
        let req = request_with_header("x-list", b"a, b\tc ~");

        let protocol_req = req.into_protocol_request().expect("must not fail");

        assert_eq!(
            protocol_req.headers,
            [
                HttpHeader {
                    name: "x-trace-id".to_string(),
                    value: "abc123".to_string(),
                },
                HttpHeader {
                    name: "x-list".to_string(),
                    value: "a, b\tc ~".to_string(),
                },
            ]
        );
    }
}
