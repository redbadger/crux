use std::fmt;
use std::sync::Arc;

use crate::middleware::{Middleware, Next};
use crate::protocol::{EffectSender, HttpResult, ProtocolRequestBuilder};
use crate::{Config, RawResponse, Request, RequestBuilder, Result};
use http::Method;
use url::Url;

/// An HTTP client, capable of sending `Request`s
///
/// Users should only interact with this type from middlewares - normal crux code should
/// make use of the `Http` capability type instead.
///
/// # Examples
///
/// ```no_run
/// use futures_util::future::BoxFuture;
/// use crux_http::middleware::{Next, Middleware};
/// use crux_http::{client::Client, Request, RequestBuilder, RawResponse, Result};
/// use crux_http::http::HeaderValue;
/// use std::time;
/// use std::sync::Arc;
///
/// // Fetches an authorization token prior to making a request
/// fn fetch_auth<'a>(mut req: Request, client: Client, next: Next<'a>) -> BoxFuture<'a, Result<RawResponse>> {
///     Box::pin(async move {
///         let auth_token = client.get("https://httpbin.org/get")
///             .await?
///             .body_string()?;
///         let value = HeaderValue::from_str(&format!("Bearer {auth_token}")).expect("valid token");
///         req.append_header("Authorization", value);
///         next.run(req, client).await
///     })
/// }
/// ```
pub struct Client {
    config: Config,
    effect_sender: Arc<dyn EffectSender + Send + Sync>,
    /// Holds the middleware stack.
    ///
    /// Note(Fishrock123): We do actually want this structure.
    /// The outer Arc allows us to clone in `.send()` without cloning the array.
    /// The Vec allows us to add middleware at runtime.
    /// The inner Arc-s allow us to implement Clone without sharing the vector with the parent.
    /// We don't use a Mutex around the Vec here because adding a middleware during execution should be an error.
    #[allow(clippy::rc_buffer)]
    middleware: Arc<Vec<Arc<dyn Middleware>>>,
}

impl Clone for Client {
    /// Clones the Client.
    ///
    /// This copies the middleware stack from the original, but shares
    /// the `HttpClient` and http client config of the original.
    /// Note that individual middleware in the middleware stack are
    /// still shared by reference.
    fn clone(&self) -> Self {
        Self {
            config: self.config.clone(),
            effect_sender: Arc::clone(&self.effect_sender),
            middleware: Arc::new(self.middleware.iter().cloned().collect()),
        }
    }
}

impl fmt::Debug for Client {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Client {{}}")
    }
}

impl Client {
    #[cfg(test)]
    pub(crate) fn new<Sender>(sender: Sender) -> Self
    where
        Sender: EffectSender + Send + Sync + 'static,
    {
        Self {
            config: Config::default(),
            effect_sender: Arc::new(sender),
            middleware: Arc::new(vec![]),
        }
    }

    #[cfg(test)]
    pub(crate) fn new_with_config<Sender>(sender: Sender, config: Config) -> Self
    where
        Sender: EffectSender + Send + Sync + 'static,
    {
        Self {
            config,
            effect_sender: Arc::new(sender),
            middleware: Arc::new(vec![]),
        }
    }

    // This is currently dead code because there's no easy way to configure a client.
    // TODO: fix that in some future PR
    #[allow(dead_code)]
    /// Push middleware onto the middleware stack.
    ///
    /// See the [middleware] submodule for more information on middleware.
    ///
    /// [middleware]: ../middleware/index.html
    pub(crate) fn with(mut self, middleware: impl Middleware) -> Self {
        let m = Arc::get_mut(&mut self.middleware)
            .expect("Registering middleware is not possible after the Client has been used");
        m.push(Arc::new(middleware));
        self
    }

    /// Send a `Request` using this client.
    ///
    /// # Errors
    /// Errors if there is an error sending the request.
    ///
    /// # Panics
    /// Panics if we can't create an HTTP request.
    pub async fn send(&self, request: impl Into<Request>) -> Result<RawResponse> {
        let mut request: Request = request.into();

        // Apply per-client default headers for any name not already set on the request.
        // keys() yields one entry per value (including duplicates), so we use is_some()
        // to skip a name once we've already appended all its values from config.
        for name in self.config.headers.keys() {
            if request.header(name).is_none() {
                for value in self.config.headers.get_all(name) {
                    request.append_header(name.clone(), value.clone());
                }
            }
        }

        let middleware = self.middleware.clone();

        let mw_stack = match request.take_middleware() {
            Some(req_mw) => {
                let mut mw = Vec::with_capacity(middleware.len() + req_mw.len());
                mw.extend(middleware.iter().cloned());
                mw.extend(req_mw);
                Arc::new(mw)
            }
            None => middleware,
        };

        let next = Next::new(&mw_stack, &|request, client| {
            Box::pin(async move {
                let request = request.into_protocol_request()?;
                match client.effect_sender.send(request).await {
                    HttpResult::Ok(response) => response.try_into(),
                    HttpResult::Err(e) => Err(e),
                }
            })
        });

        let client = Self {
            config: self.config.clone(),
            effect_sender: Arc::clone(&self.effect_sender),
            // Erase the middleware stack for the Client accessible from within middleware.
            // This avoids gratuitous circular borrow & logic issues.
            middleware: Arc::new(vec![]),
        };

        let response = next.run(request, client).await?;
        Ok(response)
    }

    /// Submit a `Request` and get the response body as bytes.
    ///
    /// # Errors
    /// Errors if there is an error sending the request
    pub async fn recv_bytes(&self, request: impl Into<Request>) -> Result<Vec<u8>> {
        let mut response = self.send(request.into()).await?;
        response.body_bytes()
    }

    /// Submit a `Request` and get the response body as a string.
    ///
    /// # Errors
    /// Errors if there is an error sending the request
    pub async fn recv_string(&self, request: impl Into<Request>) -> Result<String> {
        let mut response = self.send(request.into()).await?;
        response.body_string()
    }

    /// Submit a `Request` and decode the response body from json into a struct.
    ///
    /// # Errors
    /// Errors if there is an error sending the request
    pub async fn recv_json<T: serde::de::DeserializeOwned>(
        &self,
        request: impl Into<Request>,
    ) -> Result<T> {
        let mut response = self.send(request.into()).await?;
        response.body_json::<T>()
    }

    /// Submit a `Request` and decode the response body from form encoding into a struct.
    ///
    /// # Errors
    ///
    /// Any I/O error encountered while reading the body is immediately returned
    /// as an `Err`.
    ///
    /// If the body cannot be interpreted as valid json for the target type `T`,
    /// an `Err` is returned.
    pub async fn recv_form<T: serde::de::DeserializeOwned>(
        &self,
        request: impl Into<Request>,
    ) -> Result<T> {
        let mut response = self.send(request.into()).await?;
        response.body_form::<T>()
    }

    /// Perform an HTTP `GET` request using the `Client` connection.
    ///
    /// # Panics
    ///
    /// This will panic if a malformed URL is passed.
    ///
    /// # Errors
    ///
    /// Returns errors from the middleware, http backend, and network sockets.
    pub fn get(&self, uri: impl AsRef<str>) -> RequestBuilder<()> {
        RequestBuilder::new_for_middleware(Method::GET, self.url(uri), self.clone())
    }

    /// Perform an HTTP `HEAD` request using the `Client` connection.
    ///
    /// # Panics
    ///
    /// This will panic if a malformed URL is passed.
    ///
    /// # Errors
    ///
    /// Returns errors from the middleware, http backend, and network sockets.
    pub fn head(&self, uri: impl AsRef<str>) -> RequestBuilder<()> {
        RequestBuilder::new_for_middleware(Method::HEAD, self.url(uri), self.clone())
    }

    /// Perform an HTTP `POST` request using the `Client` connection.
    ///
    /// # Panics
    ///
    /// This will panic if a malformed URL is passed.
    ///
    /// # Errors
    ///
    /// Returns errors from the middleware, http backend, and network sockets.
    pub fn post(&self, uri: impl AsRef<str>) -> RequestBuilder<()> {
        RequestBuilder::new_for_middleware(Method::POST, self.url(uri), self.clone())
    }

    /// Perform an HTTP `PUT` request using the `Client` connection.
    ///
    /// # Panics
    ///
    /// This will panic if a malformed URL is passed.
    ///
    /// # Errors
    ///
    /// Returns errors from the middleware, http backend, and network sockets.
    pub fn put(&self, uri: impl AsRef<str>) -> RequestBuilder<()> {
        RequestBuilder::new_for_middleware(Method::PUT, self.url(uri), self.clone())
    }

    /// Perform an HTTP `DELETE` request using the `Client` connection.
    ///
    /// # Panics
    ///
    /// This will panic if a malformed URL is passed.
    ///
    /// # Errors
    ///
    /// Returns errors from the middleware, http backend, and network sockets.
    pub fn delete(&self, uri: impl AsRef<str>) -> RequestBuilder<()> {
        RequestBuilder::new_for_middleware(Method::DELETE, self.url(uri), self.clone())
    }

    /// Perform an HTTP `CONNECT` request using the `Client` connection.
    ///
    /// # Panics
    ///
    /// This will panic if a malformed URL is passed.
    ///
    /// # Errors
    ///
    /// Returns errors from the middleware, http backend, and network sockets.
    pub fn connect(&self, uri: impl AsRef<str>) -> RequestBuilder<()> {
        RequestBuilder::new_for_middleware(Method::CONNECT, self.url(uri), self.clone())
    }

    /// Perform an HTTP `OPTIONS` request using the `Client` connection.
    ///
    /// # Panics
    ///
    /// This will panic if a malformed URL is passed.
    ///
    /// # Errors
    ///
    /// Returns errors from the middleware, http backend, and network sockets.
    pub fn options(&self, uri: impl AsRef<str>) -> RequestBuilder<()> {
        RequestBuilder::new_for_middleware(Method::OPTIONS, self.url(uri), self.clone())
    }

    /// Perform an HTTP `TRACE` request using the `Client` connection.
    ///
    /// # Panics
    ///
    /// This will panic if a malformed URL is passed.
    ///
    /// # Errors
    ///
    /// Returns errors from the middleware, http backend, and network sockets.
    pub fn trace(&self, uri: impl AsRef<str>) -> RequestBuilder<()> {
        RequestBuilder::new_for_middleware(Method::TRACE, self.url(uri), self.clone())
    }

    /// Perform an HTTP `PATCH` request using the `Client` connection.
    ///
    /// # Panics
    ///
    /// This will panic if a malformed URL is passed.
    ///
    /// # Errors
    ///
    /// Returns errors from the middleware, http backend, and network sockets.
    pub fn patch(&self, uri: impl AsRef<str>) -> RequestBuilder<()> {
        RequestBuilder::new_for_middleware(Method::PATCH, self.url(uri), self.clone())
    }

    /// Perform a HTTP request with the given verb using the `Client` connection.
    ///
    /// # Panics
    ///
    /// This will panic if a malformed URL is passed.
    ///
    /// # Errors
    ///
    /// Returns errors from the middleware, http backend, and network sockets.
    pub fn request(&self, verb: Method, uri: impl AsRef<str>) -> RequestBuilder<()> {
        RequestBuilder::new_for_middleware(verb, self.url(uri), self.clone())
    }

    /// Get the current configuration.
    #[must_use]
    #[allow(clippy::missing_const_for_fn)]
    pub fn config(&self) -> &Config {
        &self.config
    }

    // private function to generate a url based on the base_path
    fn url(&self, uri: impl AsRef<str>) -> Url {
        self.config.base_url.as_ref().map_or_else(
            || uri.as_ref().parse().unwrap(),
            |base| base.join(uri.as_ref()).unwrap(),
        )
    }
}

#[cfg(test)]
mod client_tests {
    use super::Client;
    use crate::HttpError;
    use crate::protocol::{HttpRequest, HttpResponse};
    use crate::testing::FakeShell;

    #[futures_test::test]
    async fn an_http_get() {
        let shell = FakeShell::default();
        shell.provide_response(HttpResponse::ok().body("Hello World!").build());

        let client = Client::new(shell.clone());

        let mut response = client.get("https://example.com").await.unwrap();
        assert_eq!(response.body_string().unwrap(), "Hello World!");

        assert_eq!(
            shell.take_requests_received(),
            vec![HttpRequest::get("https://example.com/").build()]
        );
    }

    #[futures_test::test]
    async fn config_headers_are_sent_with_every_request() {
        let shell = FakeShell::default();
        shell.provide_response(HttpResponse::ok().build());

        let config = crate::Config::default()
            .add_header("x-api-key", "secret")
            .unwrap();
        let client = Client::new_with_config(shell.clone(), config);

        client.get("https://example.com").await.unwrap();

        let reqs = shell.take_requests_received();
        assert_eq!(reqs.len(), 1);
        assert!(
            reqs[0]
                .headers
                .iter()
                .any(|h| h.name == "x-api-key" && h.value == "secret"),
            "x-api-key config header must appear in the outgoing request"
        );
    }

    #[futures_test::test]
    async fn per_request_header_takes_precedence_over_config_header() {
        let shell = FakeShell::default();
        shell.provide_response(HttpResponse::ok().build());

        let config = crate::Config::default()
            .add_header("x-version", "config-value")
            .unwrap();
        let client = Client::new_with_config(shell.clone(), config);

        // Per-request header for the same name.
        let mut req =
            crate::Request::new(http::Method::GET, "https://example.com".parse().unwrap());
        req.insert_header("x-version", http::HeaderValue::from_static("request-value"));
        client.send(req).await.unwrap();

        let reqs = shell.take_requests_received();
        let values: Vec<&str> = reqs[0]
            .headers
            .iter()
            .filter(|h| h.name == "x-version")
            .map(|h| h.value.as_str())
            .collect();

        assert_eq!(values, ["request-value"], "per-request header must win");
    }

    #[futures_test::test]
    async fn a_non_ascii_request_header_value_fails_the_request() {
        let shell = FakeShell::default();
        let client = Client::new(shell.clone());

        let error = client
            .get("https://example.com")
            .header("content-disposition", "attachment; filename=\"résumé.pdf\"")
            .header("x-trace-id", "abc123")
            .await
            .expect_err("a value that is not ASCII must fail the request");

        let HttpError::InvalidHeaderValue(message) = &error else {
            panic!("expected InvalidHeaderValue, got {error:?}");
        };
        assert!(
            message.contains("`content-disposition`"),
            "the error must name the header"
        );
        assert!(
            shell.take_requests_received().is_empty(),
            "the shell must not receive the request"
        );
    }

    #[futures_test::test]
    async fn a_control_character_in_a_request_header_value_fails_the_request() {
        let shell = FakeShell::default();
        let client = Client::new(shell.clone());

        let error = client
            .get("https://example.com")
            .header("x-bad", "line\nbreak")
            .await
            .expect_err("a control character must fail the request");

        assert_eq!(
            error,
            HttpError::InvalidHeaderValue(
                "`x-bad` has a byte that is not visible ASCII, space or horizontal tab".to_string()
            )
        );
        assert!(
            shell.take_requests_received().is_empty(),
            "the shell must not receive the request"
        );
    }

    #[test]
    #[should_panic(expected = "`x-bad` has a byte that is not visible ASCII")]
    fn build_panics_after_an_invalid_header_value() {
        let client = Client::new(FakeShell::default());

        let _ = client
            .get("https://example.com")
            .header("x-bad", "line\nbreak")
            .build();
    }

    #[futures_test::test]
    async fn a_non_ascii_config_header_value_fails_the_request() {
        let shell = FakeShell::default();
        // `add_header` rejects this value, but the `headers` field is public.
        let mut config = crate::Config::default();
        config.headers.insert(
            "x-config-name",
            http::HeaderValue::from_bytes("Zoë".as_bytes()).unwrap(),
        );
        let client = Client::new_with_config(shell.clone(), config);

        let error = client
            .get("https://example.com")
            .await
            .expect_err("a value that is not ASCII must fail the request");

        let HttpError::InvalidHeaderValue(message) = &error else {
            panic!("expected InvalidHeaderValue, got {error:?}");
        };
        assert!(
            message.contains("`x-config-name`"),
            "the error must name the header"
        );
        assert!(
            shell.take_requests_received().is_empty(),
            "the shell must not receive the request"
        );
    }

    #[futures_test::test]
    async fn recv_bytes_returns_body() {
        let shell = FakeShell::default();
        shell.provide_response(HttpResponse::ok().body("bytes").build());
        let client = Client::new(shell);
        let bytes = client
            .recv_bytes(crate::Request::new(
                http::Method::GET,
                "https://example.com".parse().unwrap(),
            ))
            .await
            .unwrap();
        assert_eq!(bytes, b"bytes");
    }

    #[futures_test::test]
    async fn recv_string_returns_body() {
        let shell = FakeShell::default();
        shell.provide_response(HttpResponse::ok().body("hello").build());
        let client = Client::new(shell);
        let text = client
            .recv_string(crate::Request::new(
                http::Method::GET,
                "https://example.com".parse().unwrap(),
            ))
            .await
            .unwrap();
        assert_eq!(text, "hello");
    }

    #[futures_test::test]
    async fn recv_json_deserializes_body() {
        #[derive(serde::Deserialize, PartialEq, Debug)]
        struct Payload {
            value: u32,
        }
        let shell = FakeShell::default();
        shell.provide_response(
            HttpResponse::ok()
                .header("content-type", "application/json")
                .json(serde_json::json!({"value": 42}))
                .build(),
        );
        let client = Client::new(shell);
        let payload: Payload = client
            .recv_json(crate::Request::new(
                http::Method::GET,
                "https://example.com".parse().unwrap(),
            ))
            .await
            .unwrap();
        assert_eq!(payload, Payload { value: 42 });
    }

    #[futures_test::test]
    async fn recv_form_deserializes_body() {
        #[derive(serde::Deserialize, PartialEq, Debug)]
        struct Payload {
            key: String,
        }
        let shell = FakeShell::default();
        shell.provide_response(HttpResponse::ok().body("key=val").build());
        let client = Client::new(shell);
        let payload: Payload = client
            .recv_form(crate::Request::new(
                http::Method::GET,
                "https://example.com".parse().unwrap(),
            ))
            .await
            .unwrap();
        assert_eq!(payload, Payload { key: "val".into() });
    }
}
