use facet::Facet;
use facet_generate_attrs as typegen;
use http::{HeaderMap, HeaderValue};
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use thiserror::Error as ThisError;

use crate::Result;

/// An error produced when an HTTP request fails.
///
/// Variants fall into two groups:
///
/// **Serialized errors** cross the FFI boundary and are part of the protocol:
///
/// - [`Url`](HttpError::Url), [`Io`](HttpError::Io) and [`Timeout`](HttpError::Timeout):
///   the shell returns these when it cannot complete the HTTP exchange.
/// - [`InvalidHeaderValue`](HttpError::InvalidHeaderValue): `crux_http` returns this
///   before it sends the request to the shell.
///
/// **Processing errors** — generated on the Rust side after a response arrives.
/// These are never serialized or visible to shells:
///
/// - [`Http`](HttpError::Http) — produced by `Response::new()` when the server returns
///   a 4xx or 5xx status, and **only** then. At the *protocol* level these arrive as
///   [`HttpResult::Ok`](crate::protocol::HttpResult::Ok); `Response::new()` converts
///   them here, so app code using `crux_http::Result<Response<T>>` will see them as
///   `Err(HttpError::Http { code, .. })` — **never** as `Ok(response)` with an error
///   status.
/// - [`Json`](HttpError::Json) — produced when response body deserialisation fails.
/// - [`BodyAlreadyTaken`](HttpError::BodyAlreadyTaken) — a caller took the response body
///   twice.
/// - [`InvalidStatusCode`](HttpError::InvalidStatusCode) — the shell sent a status that
///   isn't valid HTTP.
///
/// # Reading what the server said
///
/// Because a rejection arrives as an error rather than a response, everything the server
/// sent with it lives on this type: [`HttpError::body`] and [`HttpError::body_json`] for
/// the body, [`HttpError::header`] and [`HttpError::content_type`] for the headers. No
/// matching on the variant's fields required:
///
/// ```
/// # use serde::Deserialize;
/// #[derive(Deserialize)]
/// struct ApiError {
///     error: String,
/// }
///
/// // the `crux_http::Result` a feature receives when the server rejects a request
/// let result: crux_http::Result<crux_http::Response<Vec<u8>>> =
///     crux_http::testing::rejection(409, r#"{"error":"that overlaps a booked day"}"#);
///
/// let error = result.expect_err("a 409 is never Ok");
/// assert_eq!(error.code(), Some(409));
/// assert_eq!(
///     error.body_json::<ApiError>().unwrap().error,
///     "that overlaps a booked day"
/// );
/// ```
#[derive(Facet, Serialize, Deserialize, PartialEq, Eq, Clone, ThisError, Debug)]
#[repr(C)]
#[facet(typegen::namespace = "crux_http")]
pub enum HttpError {
    // Note: the serialized variants (Url, Io, Timeout, InvalidHeaderValue) must come
    // before the skipped variants, in this order, to keep their indices across the FFI.
    /// The request URL could not be parsed.
    #[error("URL parse error: {0}")]
    Url(String),
    /// An IO error prevented the request from completing.
    #[error("IO error: {0}")]
    Io(String),
    /// The request timed out before a response was received.
    #[error("Timeout")]
    Timeout,
    /// A request header has a value that `crux_http` doesn't send.
    ///
    /// A request header value can contain only visible ASCII, space (SP) and horizontal
    /// tab (HTAB), as RFC 9110 (section 5.5) recommends for a sender. The HTTP clients in the
    /// shells either reject other bytes (`OkHttp`) or send them in a different encoding
    /// (`fetch`). So `crux_http` examines each value before it sends the request. If a
    /// value has a different byte, the request fails with this error, and the shell
    /// doesn't receive it.
    ///
    /// The `String` describes the problem. When a request fails, it names the header.
    /// It doesn't contain the value, because the value can be a secret (for example, a
    /// token in `Authorization`).
    #[error("invalid header value: {0}")]
    InvalidHeaderValue(String),

    // Internal only — not serialized, never sent over the FFI boundary.
    /// The exchange completed, but the server answered with a 4xx or 5xx status.
    ///
    /// This is what a feature receives *instead of* a [`Response`](crate::Response)
    /// when the server rejects a request, so it is the only place a rejection can be
    /// handled — and a rejection is the only thing that produces it. Nothing else in the
    /// crate raises an `Http`, so `matches!(error, HttpError::Http { .. })` (or, more
    /// simply, [`code`](HttpError::code) returning `Some`) means the server said no.
    ///
    /// `body` is the response body exactly as the server sent it. Body decoding
    /// (`expect_json`, `expect_string`) is skipped for an error status, so a server's
    /// error envelope — `{"error": "…"}`, an RFC 7807 `problem+json` document, a plain
    /// sentence — survives here even for a request built with
    /// [`expect_json`](crate::command::RequestBuilder::expect_json). Read it with
    /// [`HttpError::body`] or [`HttpError::body_json`] rather than destructuring.
    ///
    /// `code` is the status code and `message` its canonical reason phrase (e.g.
    /// `"409 Conflict"`) — a description of the status, never the server's own
    /// explanation. [`Display`](std::fmt::Display) shows only those two, so an app that
    /// reports `error.to_string()` to a user shows `"HTTP error 409: 409 Conflict"` and
    /// discards whatever the server took the trouble to say.
    ///
    /// `headers` are the rejected response's headers, because a rejection's *policy* often
    /// lives there and nowhere else: `Retry-After` on a 429 or 503, `WWW-Authenticate` on
    /// a 401, rate-limit headers, or the `Content-Type` that says whether the body is JSON,
    /// HTML or prose. Read them with [`HttpError::header`], [`HttpError::content_type`] or
    /// [`HttpError::headers`]. A rejection that sent no headers has an empty map, not an
    /// absent one — there was always a response here, which is what distinguishes this
    /// variant from every other.
    ///
    /// (The map is boxed only to keep `HttpError` small: a bare `HeaderMap` is 96 bytes, and
    /// this type is the `Err` of nearly every function in the crate.)
    ///
    /// The variant is `#[non_exhaustive]`: only `crux_http` constructs it, so that what a
    /// rejection carries can grow without breaking you. Match it with `{ code, .. }` and
    /// read the rest through the accessors above; in tests, build one with
    /// [`rejection`](crate::testing::rejection) or
    /// [`rejection_from`](crate::testing::rejection_from).
    #[error("HTTP error {code}: {message}")]
    #[serde(skip)]
    #[facet(skip)]
    #[non_exhaustive]
    Http {
        code: u16,
        message: String,
        #[facet(opaque)]
        headers: Box<HeaderMap>,
        body: Vec<u8>,
    },
    /// A response body could not be deserialized (or a request body serialized).
    #[error("JSON serialization error: {0}")]
    #[serde(skip)]
    #[facet(skip)]
    Json(String),

    /// The response body had already been taken.
    ///
    /// A caller error rather than anything the server did: [`body_bytes`], [`body_string`]
    /// and [`body_json`] all *take* the body, so only the first call can succeed. It carries
    /// nothing, because the caller still holds the [`Response`](crate::Response) and so
    /// already has its status and headers.
    ///
    /// [`body_bytes`]: crate::Response::body_bytes
    /// [`body_string`]: crate::Response::body_string
    /// [`body_json`]: crate::Response::body_json
    #[error("response body had already been taken")]
    #[serde(skip)]
    #[facet(skip)]
    BodyAlreadyTaken,

    /// The shell sent a status code that is not valid HTTP (outside the range 100–999).
    ///
    /// The response never became one, so there is nothing to read from it. This means the
    /// shell is misbehaving, not that the request was rejected.
    #[error("invalid HTTP status code: {0}")]
    #[serde(skip)]
    #[facet(skip)]
    InvalidStatusCode(u16),
}

impl HttpError {
    /// The error for a request header value that `crux_http` doesn't send.
    ///
    /// The message names the header but doesn't contain the value, because the value
    /// can be a secret.
    pub(crate) fn invalid_header_value(name: impl http::header::IntoHeaderName) -> Self {
        // `IntoHeaderName` doesn't give access to the name, so put it in a map to get
        // a `HeaderName`.
        let mut headers = http::HeaderMap::new();
        headers.insert(name, http::HeaderValue::from_static(""));
        let name = headers.keys().next().map_or("", http::HeaderName::as_str);
        Self::InvalidHeaderValue(format!(
            "`{name}` has a byte that is not visible ASCII, space or horizontal tab"
        ))
    }
}

impl HttpError {
    /// The status the server rejected the request with.
    ///
    /// `Some` if and only if this error *is* a rejection — nothing else in the crate carries
    /// a status. `None` covers everything the server didn't decide: transport failures, a
    /// body that wouldn't deserialize, a body taken twice, and a status the shell sent that
    /// wasn't valid HTTP (that one keeps its number on
    /// [`InvalidStatusCode`](HttpError::InvalidStatusCode), which is not a status a server
    /// ever answered with).
    ///
    /// # Examples
    ///
    /// ```
    /// # use crux_http::HttpError;
    /// let error: HttpError = crux_http::testing::rejection::<Vec<u8>>(404, "")
    ///     .expect_err("a 404 is never Ok");
    /// assert_eq!(error.code(), Some(404));
    ///
    /// assert_eq!(HttpError::Timeout.code(), None);
    /// assert_eq!(HttpError::InvalidStatusCode(999).code(), None);
    /// ```
    #[must_use]
    pub const fn code(&self) -> Option<u16> {
        match self {
            Self::Http { code, .. } => Some(*code),
            _ => None,
        }
    }

    /// The raw response body that came with an error status, if there was one.
    ///
    /// This is the server's own account of why it rejected the request — usually far
    /// more useful to a user than [`Display`](std::fmt::Display), which can only report
    /// the status. `None` for anything that isn't a rejection, and for a rejection whose
    /// body was empty — every real 4xx arrives with bytes, and `Some(&[])` would only make
    /// the obvious `if let Some(body)` idiom display blanks.
    ///
    /// # Examples
    ///
    /// ```
    /// let error = crux_http::testing::rejection::<Vec<u8>>(422, "name is required")
    ///     .expect_err("a 422 is never Ok");
    /// assert_eq!(error.body(), Some(&b"name is required"[..]));
    /// ```
    #[must_use]
    pub fn body(&self) -> Option<&[u8]> {
        match self {
            Self::Http { body, .. } if !body.is_empty() => Some(body),
            _ => None,
        }
    }

    /// A header from the rejected response.
    ///
    /// Some of what an app needs to *act on* a rejection is only in the headers:
    /// `Retry-After` on a 429 or 503, `WWW-Authenticate` on a 401, rate-limit headers.
    /// None of it can be recovered from the status or the body.
    ///
    /// Returns `None` for anything that isn't a rejection, and for a name the rejected
    /// response didn't carry. Lookup is case-insensitive, as HTTP requires.
    ///
    /// # Examples
    ///
    /// ```
    /// # use crux_http::{protocol::HttpResponse, testing::rejection_from};
    /// let error = rejection_from::<Vec<u8>>(
    ///     HttpResponse::status(429).header("retry-after", "30").build(),
    /// )
    /// .expect_err("a 429 is never Ok");
    ///
    /// assert_eq!(error.header("Retry-After").unwrap(), "30");
    /// ```
    #[must_use]
    pub fn header(&self, name: impl http::header::AsHeaderName) -> Option<&HeaderValue> {
        self.headers()?.get(name)
    }

    /// All headers from the rejected response.
    ///
    /// The escape hatch for anything [`HttpError::header`] and
    /// [`HttpError::content_type`] don't cover — multi-value headers, iteration, or
    /// forwarding the lot to a logger.
    ///
    /// `Some` for a rejection — possibly an empty map, if the server sent no headers — and
    /// `None` for every other error, none of which had a response behind them.
    #[must_use]
    pub fn headers(&self) -> Option<&HeaderMap> {
        match self {
            Self::Http { headers, .. } => Some(headers),
            _ => None,
        }
    }

    /// The content type of the error response body, if it declared one.
    ///
    /// Tells an error envelope (`application/json`) from an RFC 7807 document
    /// (`application/problem+json`) from a proxy's HTML page (`text/html`) — which decides
    /// whether it is worth handing the body to [`HttpError::body_json`], and whether the
    /// body is safe to show a user as text.
    ///
    /// # Examples
    ///
    /// ```
    /// # use crux_http::{protocol::HttpResponse, testing::rejection_from};
    /// let error = rejection_from::<Vec<u8>>(
    ///     HttpResponse::status(400)
    ///         .header("content-type", "application/problem+json")
    ///         .body(br#"{"detail":"nope"}"#.to_vec())
    ///         .build(),
    /// )
    /// .expect_err("a 400 is never Ok");
    ///
    /// assert_eq!(
    ///     error.content_type().map(|mime| mime.to_string()),
    ///     Some("application/problem+json".to_string())
    /// );
    /// ```
    #[must_use]
    pub fn content_type(&self) -> Option<mime::Mime> {
        let value = self.header(http::header::CONTENT_TYPE)?;
        std::str::from_utf8(value.as_bytes()).ok()?.parse().ok()
    }

    /// Deserialize the error response body from JSON.
    ///
    /// Works for any JSON error shape — deserialize into your API's own envelope, or
    /// into an RFC 7807 `problem+json` struct, or into [`serde_json::Value`] if you
    /// don't know which you'll get.
    ///
    /// # Errors
    ///
    /// Returns [`HttpError::Json`] if the error carries no body, or if the body is not
    /// valid JSON for `T`.
    ///
    /// # Examples
    ///
    /// ```
    /// # use serde::Deserialize;
    /// #[derive(Deserialize)]
    /// struct Problem {
    ///     detail: String,
    /// }
    ///
    /// let error = crux_http::testing::rejection::<Vec<u8>>(
    ///     409,
    ///     r#"{"title":"Conflict","detail":"that would create a management cycle"}"#,
    /// )
    /// .expect_err("a 409 is never Ok");
    ///
    /// let problem: Problem = error.body_json().unwrap();
    /// assert_eq!(problem.detail, "that would create a management cycle");
    /// ```
    pub fn body_json<T: DeserializeOwned>(&self) -> Result<T> {
        let body = self
            .body()
            .ok_or_else(|| Self::Json("error has no response body".to_string()))?;
        serde_json::from_slice(body).map_err(Self::from)
    }
}

impl From<std::io::Error> for HttpError {
    fn from(e: std::io::Error) -> Self {
        Self::Io(e.to_string())
    }
}

impl From<serde_json::Error> for HttpError {
    fn from(e: serde_json::Error) -> Self {
        Self::Json(e.to_string())
    }
}

impl From<url::ParseError> for HttpError {
    fn from(e: url::ParseError) -> Self {
        Self::Url(e.to_string())
    }
}

impl From<serde_qs::Error> for HttpError {
    fn from(e: serde_qs::Error) -> Self {
        Self::Json(e.to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_error_display() {
        let error = HttpError::Http {
            code: 400,
            message: "Bad Request".to_string(),
            headers: Box::default(),
            body: vec![],
        };
        assert_eq!(error.to_string(), "HTTP error 400: Bad Request");
    }

    #[test]
    fn http_code_is_plain_u16() {
        // The code field is a u16, so any valid status code literal works.
        let error = HttpError::Http {
            code: 404u16,
            message: "Not Found".to_string(),
            headers: Box::default(),
            body: vec![],
        };
        assert_eq!(error.to_string(), "HTTP error 404: Not Found");
    }

    #[test]
    fn io_error_converts_to_io_variant() {
        let io_err = std::io::Error::new(std::io::ErrorKind::NotFound, "file not found");
        let http_err = HttpError::from(io_err);
        assert!(matches!(http_err, HttpError::Io(_)));
        assert_eq!(http_err.to_string(), "IO error: file not found");
    }

    #[test]
    fn serde_json_error_converts_to_json_variant() {
        let json_err: serde_json::Error =
            serde_json::from_str::<serde_json::Value>("{bad}").unwrap_err();
        let http_err = HttpError::from(json_err);
        assert!(matches!(http_err, HttpError::Json(_)));
    }

    #[test]
    fn url_parse_error_converts_to_url_variant() {
        let url_err = url::Url::parse("not a url").unwrap_err();
        let http_err = HttpError::from(url_err);
        assert!(matches!(http_err, HttpError::Url(_)));
    }

    #[test]
    fn accessors_read_the_error_response() {
        let mut headers = HeaderMap::new();
        headers.insert(
            http::header::CONTENT_TYPE,
            HeaderValue::from_static("application/json"),
        );
        let error = HttpError::Http {
            code: 409,
            message: "409 Conflict".to_string(),
            headers: Box::new(headers),
            body: br#"{"error":"already booked"}"#.to_vec(),
        };

        assert_eq!(error.code(), Some(409));
        assert_eq!(error.body(), Some(&br#"{"error":"already booked"}"#[..]));
        let body: serde_json::Value = error.body_json().expect("body is JSON");
        assert_eq!(body["error"], "already booked");
        assert_eq!(error.content_type(), Some(mime::APPLICATION_JSON));
        // HTTP header names are case-insensitive; HeaderMap handles that for us.
        assert_eq!(error.header("Content-Type").unwrap(), "application/json");
        assert_eq!(error.header("x-absent"), None);
    }

    #[test]
    fn there_are_no_headers_without_a_response() {
        // A transport error never had a response, so there is nothing to describe.
        assert_eq!(HttpError::Timeout.header("retry-after"), None);
        assert_eq!(HttpError::Timeout.headers(), None);
        assert_eq!(HttpError::Timeout.content_type(), None);

        // Nor does a status the crate rejected before a response existed. That is no longer
        // an `Http` at all, which is the point of the variant: it was never a rejection.
        let error = HttpError::InvalidStatusCode(999);
        assert_eq!(error.header("retry-after"), None);
        assert_eq!(error.headers(), None);
        assert_eq!(error.content_type(), None);

        // Whereas a rejection always has a header map, even when the server sent nothing in
        // it — so `headers()` is `Some(&empty)` here, never `None`. That is the whole
        // distinction the accessor draws: `None` means "not a rejection".
        let error = HttpError::Http {
            code: 500,
            message: "500 Internal Server Error".to_string(),
            headers: Box::default(),
            body: vec![],
        };
        assert!(error.headers().expect("a rejection has headers").is_empty());
        assert_eq!(error.content_type(), None);
    }

    /// `Retry-After` is the case that cannot be recovered any other way: it is not in the
    /// status, and not in the body.
    #[test]
    fn retry_after_survives_on_the_error() {
        let error = crate::testing::rejection_from::<Vec<u8>>(
            crate::HttpResponse::status(429)
                .header("retry-after", "30")
                .build(),
        )
        .expect_err("a 429 is never Ok");

        assert_eq!(error.header("retry-after").unwrap(), "30");
    }

    #[test]
    fn accessors_are_empty_for_errors_without_a_response() {
        // A transport error never had a response to read.
        let error = HttpError::Timeout;
        assert_eq!(error.code(), None);
        assert_eq!(error.body(), None);
        assert!(matches!(
            error.body_json::<serde_json::Value>(),
            Err(HttpError::Json(_))
        ));

        // Nor do the two errors the crate raises itself, neither of which is a rejection.
        assert_eq!(HttpError::BodyAlreadyTaken.body(), None);
        assert_eq!(HttpError::InvalidStatusCode(999).body(), None);

        // A rejection that sent no body still reports its status.
        let error = HttpError::Http {
            code: 500,
            message: "500 Internal Server Error".to_string(),
            headers: Box::default(),
            body: vec![],
        };
        assert_eq!(error.code(), Some(500));
        assert_eq!(error.body(), None);
    }

    /// The invariant this split exists to establish: a status on the error means the server
    /// rejected the request, and nothing else does.
    #[test]
    fn only_a_rejection_has_a_code() {
        assert_eq!(
            crate::testing::rejection::<Vec<u8>>(409, "")
                .expect_err("a 409 is never Ok")
                .code(),
            Some(409)
        );

        assert_eq!(HttpError::BodyAlreadyTaken.code(), None);
        assert_eq!(HttpError::InvalidStatusCode(999).code(), None);
        assert_eq!(HttpError::Timeout.code(), None);
        assert_eq!(HttpError::Io("refused".to_string()).code(), None);
        assert_eq!(HttpError::Url("bad".to_string()).code(), None);
        assert_eq!(HttpError::Json("nope".to_string()).code(), None);
        assert_eq!(
            HttpError::InvalidHeaderValue("`x-name`".to_string()).code(),
            None
        );
    }

    #[test]
    fn the_new_variants_display_usefully() {
        assert_eq!(
            HttpError::BodyAlreadyTaken.to_string(),
            "response body had already been taken"
        );
        assert_eq!(
            HttpError::InvalidStatusCode(999).to_string(),
            "invalid HTTP status code: 999"
        );
    }

    #[test]
    fn an_empty_body_reads_as_no_body() {
        let error = HttpError::Http {
            code: 404,
            message: "404 Not Found".to_string(),
            headers: Box::default(),
            body: vec![],
        };
        assert_eq!(error.body(), None);
    }

    #[test]
    fn body_json_reports_a_body_that_is_not_json() {
        let error = HttpError::Http {
            code: 502,
            message: "502 Bad Gateway".to_string(),
            headers: Box::default(),
            body: b"<html>nginx</html>".to_vec(),
        };
        assert!(matches!(
            error.body_json::<serde_json::Value>(),
            Err(HttpError::Json(_))
        ));
        // ... but the raw body is still there to log or display.
        assert_eq!(error.body(), Some(&b"<html>nginx</html>"[..]));
    }

    /// The shells decode `HttpError` by variant index, so the serialized variants must
    /// keep their indices when a variant is added.
    #[test]
    fn serialized_variants_keep_their_ffi_index() {
        use crux_core::bridge::{BincodeFfiFormat, FfiFormat};

        let cases = [
            (HttpError::Url("bad".to_string()), 0u32),
            (HttpError::Io("refused".to_string()), 1),
            (HttpError::Timeout, 2),
            (HttpError::InvalidHeaderValue("`x-name`".to_string()), 3),
        ];

        for (error, index) in cases {
            let mut bytes = Vec::new();
            BincodeFfiFormat::serialize(&mut bytes, &error).expect("serializable");
            assert_eq!(
                bytes[..4],
                index.to_le_bytes(),
                "{error:?} must have index {index}"
            );
            let back: HttpError = BincodeFfiFormat::deserialize(&bytes).expect("deserializable");
            assert_eq!(back, error);
        }
    }

    #[test]
    fn serde_qs_error_converts_to_json_variant() {
        let qs_err: serde_qs::Error =
            serde_qs::from_str::<std::collections::HashMap<String, String>>("%bad%").unwrap_err();
        let http_err = HttpError::from(qs_err);
        assert!(matches!(http_err, HttpError::Json(_)));
    }
}
