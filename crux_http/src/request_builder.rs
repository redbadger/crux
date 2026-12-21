use crate::body::Body;
use crate::{Client, HttpError, RawResponse, Request, Result, middleware::Middleware};
use http::HeaderValue;

use futures_util::future::BoxFuture;
use http::Method;
use mime::Mime;
use serde::{Serialize, de::DeserializeOwned};
use url::Url;

use std::{fmt, marker::PhantomData};

/// Request Builder
///
/// Provides an ergonomic way to chain the creation of a request.
/// This is generally accessed as the return value from `Http::{method}()`.
///
/// # Examples
///
/// ```no_run
/// use crux_http::mime;
/// # enum Event { ReceiveResponse(crux_http::Result<crux_http::Response<Vec<u8>>>) }
/// # #[crux_core::macros::effect]
/// # enum Effect { Http(crux_http::HttpRequest) }
/// # type Http = crux_http::Http<Effect, Event>;
/// let cmd = Http::post("https://httpbin.org/post")
///     .body("<html>hi</html>")
///     .header("custom-header", "value")
///     .content_type(mime::TEXT_HTML)
///     .build()
///     .then_send(Event::ReceiveResponse);
/// ```
#[must_use]
pub struct RequestBuilder<Event, ExpectBody = Vec<u8>> {
    /// Holds the state of the request.
    req: Option<Request>,

    /// The first error from a builder method. The request fails with it when it is sent.
    error: Option<HttpError>,

    client: Client,

    phantom_event: PhantomData<fn() -> Event>,

    phantom_expect: PhantomData<fn() -> ExpectBody>,
}

impl RequestBuilder<(), Vec<u8>> {
    pub(crate) fn new_for_middleware(method: Method, url: Url, client: Client) -> Self {
        Self {
            req: Some(Request::new(method, url)),
            error: None,
            client,
            phantom_event: PhantomData,
            phantom_expect: PhantomData,
        }
    }
}

impl<Event, ExpectBody> RequestBuilder<Event, ExpectBody>
where
    Event: 'static,
    ExpectBody: 'static,
{
    /// Sets a header on the request.
    ///
    /// # Examples
    ///
    /// ```no_run
    /// # enum Event { ReceiveResponse(crux_http::Result<crux_http::Response<Vec<u8>>>) }
    /// # #[crux_core::macros::effect]
    /// # enum Effect { Http(crux_http::HttpRequest) }
    /// # type Http = crux_http::Http<Effect, Event>;
    /// let cmd = Http::get("https://httpbin.org/get")
    ///     .body("<html>hi</html>")
    ///     .header("header-name", "header-value")
    ///     .build()
    ///     .then_send(Event::ReceiveResponse);
    /// ```
    /// # Panics
    /// Panics if the `RequestBuilder` has not been initialized.
    ///
    /// # Errors
    /// If `value` has a byte that is not visible ASCII, space (SP) or horizontal tab
    /// (HTAB), the request fails with [`HttpError::InvalidHeaderValue`]. The shell
    /// doesn't receive the request.
    ///
    /// [`HttpError::InvalidHeaderValue`]: crate::HttpError::InvalidHeaderValue
    pub fn header(
        mut self,
        name: impl http::header::IntoHeaderName,
        value: impl AsRef<str>,
    ) -> Self {
        // `from_bytes` rejects a control character. `into_protocol_request` rejects a
        // byte above 0x7F when the request is sent.
        match HeaderValue::from_bytes(value.as_ref().as_bytes()) {
            Ok(value) => {
                self.req.as_mut().unwrap().insert_header(name, value);
            }
            Err(_) => {
                self.error
                    .get_or_insert_with(|| HttpError::invalid_header_value(name));
            }
        }
        self
    }

    /// Sets the Content-Type header on the request.
    ///
    /// # Examples
    ///
    /// ```no_run
    /// # use crux_http::mime;
    /// # enum Event { ReceiveResponse(crux_http::Result<crux_http::Response<Vec<u8>>>) }
    /// # #[crux_core::macros::effect]
    /// # enum Effect { Http(crux_http::HttpRequest) }
    /// # type Http = crux_http::Http<Effect, Event>;
    /// let cmd = Http::get("https://httpbin.org/get")
    ///     .content_type(mime::TEXT_HTML)
    ///     .build()
    ///     .then_send(Event::ReceiveResponse);
    /// ```
    ///
    /// # Panics
    /// Panics if the `RequestBuilder` has not been initialized.
    pub fn content_type(mut self, content_type: impl Into<Mime>) -> Self {
        self.req
            .as_mut()
            .unwrap()
            .set_content_type(&content_type.into());
        self
    }

    /// Sets the body of the request from any type with implements `Into<Body>`, for example, any type with is `AsyncRead`.
    /// # Mime
    ///
    /// The encoding is set to `application/octet-stream`.
    ///
    /// # Examples
    ///
    /// ```no_run
    /// # enum Event { ReceiveResponse(crux_http::Result<crux_http::Response<Vec<u8>>>) }
    /// # #[crux_core::macros::effect]
    /// # enum Effect { Http(crux_http::HttpRequest) }
    /// # type Http = crux_http::Http<Effect, Event>;
    /// use serde_json::json;
    /// use crux_http::mime;
    /// let cmd = Http::post("https://httpbin.org/post")
    ///     .body(json!({"any": "Into<Body>"}))
    ///     .content_type(mime::TEXT_HTML)
    ///     .build()
    ///     .then_send(Event::ReceiveResponse);
    /// ```
    /// # Panics
    /// Panics if the `RequestBuilder` has not been initialized.
    pub fn body(mut self, body: impl Into<Body>) -> Self {
        self.req.as_mut().unwrap().set_body(body);
        self
    }

    /// Pass JSON as the request body.
    ///
    /// # Mime
    ///
    /// The encoding is set to `application/json`.
    ///
    /// # Errors
    ///
    /// This method will return an error if the provided data could not be serialized to JSON.
    ///
    /// # Examples
    ///
    /// ```no_run
    /// # use serde::{Deserialize, Serialize};
    /// # enum Event { ReceiveResponse(crux_http::Result<crux_http::Response<Vec<u8>>>) }
    /// # #[crux_core::macros::effect]
    /// # enum Effect { Http(crux_http::HttpRequest) }
    /// # type Http = crux_http::Http<Effect, Event>;
    /// #[derive(Deserialize, Serialize)]
    /// struct Ip {
    ///     ip: String
    /// }
    ///
    /// let data = &Ip { ip: "129.0.0.1".into() };
    /// let cmd = Http::post("https://httpbin.org/post")
    ///     .body_json(data)
    ///     .expect("could not serialize body")
    ///     .build()
    ///     .then_send(Event::ReceiveResponse);
    /// ```
    pub fn body_json(self, json: &impl Serialize) -> Result<Self> {
        Ok(self.body(Body::from_json(json)?))
    }

    /// Pass a string as the request body.
    ///
    /// # Mime
    ///
    /// The encoding is set to `text/plain; charset=utf-8`.
    ///
    /// # Examples
    ///
    /// ```no_run
    /// # enum Event { ReceiveResponse(crux_http::Result<crux_http::Response<Vec<u8>>>) }
    /// # #[crux_core::macros::effect]
    /// # enum Effect { Http(crux_http::HttpRequest) }
    /// # type Http = crux_http::Http<Effect, Event>;
    /// let cmd = Http::post("https://httpbin.org/post")
    ///     .body_string("hello_world".to_string())
    ///     .build()
    ///     .then_send(Event::ReceiveResponse);
    /// ```
    pub fn body_string(self, string: String) -> Self {
        self.body(Body::from_string(string))
    }

    /// Pass bytes as the request body.
    ///
    /// # Mime
    ///
    /// The encoding is set to `application/octet-stream`.
    ///
    /// # Examples
    ///
    /// ```no_run
    /// # enum Event { ReceiveResponse(crux_http::Result<crux_http::Response<Vec<u8>>>) }
    /// # #[crux_core::macros::effect]
    /// # enum Effect { Http(crux_http::HttpRequest) }
    /// # type Http = crux_http::Http<Effect, Event>;
    /// let cmd = Http::post("https://httpbin.org/post")
    ///     .body_bytes(b"hello_world".to_owned())
    ///     .build()
    ///     .then_send(Event::ReceiveResponse);
    /// ```
    pub fn body_bytes(self, bytes: impl AsRef<[u8]>) -> Self {
        self.body(Body::from(bytes.as_ref()))
    }

    /// Pass form data as the request body. The form data needs to be
    /// serializable to name-value pairs.
    ///
    /// # Mime
    ///
    /// The `content-type` is set to `application/x-www-form-urlencoded`.
    ///
    /// # Errors
    ///
    /// An error will be returned if the provided data cannot be serialized to
    /// form data.
    ///
    /// # Examples
    ///
    /// ```no_run
    /// # use std::collections::HashMap;
    /// # enum Event { ReceiveResponse(crux_http::Result<crux_http::Response<Vec<u8>>>) }
    /// # #[crux_core::macros::effect]
    /// # enum Effect { Http(crux_http::HttpRequest) }
    /// # type Http = crux_http::Http<Effect, Event>;
    /// let form_data = HashMap::from([
    ///     ("name", "Alice"),
    ///     ("location", "UK"),
    /// ]);
    /// let cmd = Http::post("https://httpbin.org/post")
    ///     .body_form(&form_data)
    ///     .expect("could not serialize body")
    ///     .build()
    ///     .then_send(Event::ReceiveResponse);
    /// ```
    pub fn body_form(self, form: &impl Serialize) -> Result<Self> {
        Ok(self.body(Body::from_form(form)?))
    }

    /// Set the URL querystring.
    ///
    /// # Examples
    ///
    /// ```no_run
    /// # use serde::{Deserialize, Serialize};
    /// # enum Event { ReceiveResponse(crux_http::Result<crux_http::Response<Vec<u8>>>) }
    /// # #[crux_core::macros::effect]
    /// # enum Effect { Http(crux_http::HttpRequest) }
    /// # type Http = crux_http::Http<Effect, Event>;
    /// #[derive(Serialize, Deserialize)]
    /// struct Index {
    ///     page: u32
    /// }
    ///
    /// let query = Index { page: 2 };
    /// let cmd = Http::post("https://httpbin.org/post")
    ///     .query(&query)
    ///     .expect("could not serialize query string")
    ///     .build()
    ///     .then_send(Event::ReceiveResponse);
    /// ```
    /// # Panics
    /// Panics if the `RequestBuilder` has not been initialized.
    /// # Errors
    /// Returns an error if the query string cannot be serialized.
    pub fn query(mut self, query: &impl Serialize) -> std::result::Result<Self, HttpError> {
        self.req.as_mut().unwrap().set_query(query)?;

        Ok(self)
    }

    /// Push middleware onto a per-request middleware stack.
    ///
    /// **Important**: Setting per-request middleware incurs extra allocations.
    /// Creating a `Client` with middleware is recommended.
    ///
    /// Client middleware is run before per-request middleware.
    ///
    /// See the [middleware] submodule for more information on middleware.
    ///
    /// [middleware]: ../middleware/index.html
    ///
    /// # Examples
    ///
    /// ```no_run
    /// # enum Event { ReceiveResponse(crux_http::Result<crux_http::Response<Vec<u8>>>) }
    /// # #[crux_core::macros::effect]
    /// # enum Effect { Http(crux_http::HttpRequest) }
    /// # type Http = crux_http::Http<Effect, Event>;
    /// let cmd = Http::get("https://httpbin.org/redirect/2")
    ///     .middleware(crux_http::middleware::Redirect::default())
    ///     .build()
    ///     .then_send(Event::ReceiveResponse);
    /// ```
    /// # Panics
    /// Panics if the `RequestBuilder` has not been initialized.
    pub fn middleware(mut self, middleware: impl Middleware) -> Self {
        self.req.as_mut().unwrap().middleware(middleware);
        self
    }

    /// Return the constructed `Request`.
    ///
    /// # Panics
    /// Panics if the `RequestBuilder` has not been initialized, or if a builder method
    /// failed (for example, [`header`](Self::header) with an invalid value). `build`
    /// can't return the error. To get it as an error, send the request with `.await`.
    #[must_use]
    pub fn build(self) -> Request {
        if let Some(error) = self.error {
            panic!("{error}");
        }
        self.req.unwrap()
    }

    /// Decode a String from the response body prior to dispatching it to the apps `update`
    /// function.
    ///
    /// This has no effect when used with the [async API](RequestBuilder::send_async).
    ///
    /// # Examples
    ///
    /// ```no_run
    /// # enum Event { ReceiveResponse(crux_http::Result<crux_http::Response<String>>) }
    /// # #[crux_core::macros::effect]
    /// # enum Effect { Http(crux_http::HttpRequest) }
    /// # type Http = crux_http::Http<Effect, Event>;
    /// let cmd = Http::post("https://httpbin.org/post")
    ///     .expect_string()
    ///     .build()
    ///     .then_send(Event::ReceiveResponse);
    /// ```
    pub fn expect_string(self) -> RequestBuilder<Event, String> {
        RequestBuilder {
            req: self.req,
            error: self.error,
            client: self.client,
            phantom_event: PhantomData,
            phantom_expect: PhantomData,
        }
    }

    /// Decode a `T` from a JSON response body prior to dispatching it to the apps `update`
    /// function.
    ///
    /// This has no effect when used with the [async API](RequestBuilder::send_async).
    ///
    /// # Examples
    ///
    /// ```no_run
    /// # use serde::{Deserialize, Serialize};
    /// # enum Event { ReceiveResponse(crux_http::Result<crux_http::Response<Slideshow>>) }
    /// # #[crux_core::macros::effect]
    /// # enum Effect { Http(crux_http::HttpRequest) }
    /// # type Http = crux_http::Http<Effect, Event>;
    /// #[derive(Deserialize)]
    /// struct Response {
    ///     slideshow: Slideshow
    /// }
    ///
    /// #[derive(Deserialize)]
    /// struct Slideshow {
    ///     author: String
    /// }
    ///
    /// let cmd = Http::post("https://httpbin.org/json")
    ///     .expect_json::<Slideshow>()
    ///     .build()
    ///     .then_send(Event::ReceiveResponse);
    /// ```
    pub fn expect_json<T>(self) -> RequestBuilder<Event, T>
    where
        T: DeserializeOwned + 'static,
    {
        RequestBuilder {
            req: self.req,
            error: self.error,
            client: self.client,
            phantom_event: PhantomData,
            phantom_expect: PhantomData,
        }
    }

    /// Sends the constructed `Request` and returns a future that resolves to [`RawResponse`].
    /// but does not consume it or convert the body to an expected format.
    ///
    /// Note that this is equivalent to calling `.into_future()` on the `RequestBuilder`, which
    /// will happen implicitly when calling `.await` on the builder, which does implement
    /// [`IntoFuture`](std::future::IntoFuture). Calling `.await` on the builder is recommended.
    ///
    /// Not all code working with futures (such as the `join` macro) works with `IntoFuture` (yet?), so this
    /// method is provided as a more discoverable `.into_future` alias, and may be deprecated later.
    pub fn send_async(self) -> BoxFuture<'static, Result<RawResponse>> {
        <Self as std::future::IntoFuture>::into_future(self)
    }
}

impl<T, Eb> std::future::IntoFuture for RequestBuilder<T, Eb> {
    type Output = Result<RawResponse>;

    type IntoFuture = BoxFuture<'static, Result<RawResponse>>;

    /// Sends the constructed `Request` and returns a future that resolves to the response
    fn into_future(self) -> Self::IntoFuture {
        Box::pin(async move {
            if let Some(error) = self.error {
                return Err(error);
            }
            self.client.send(self.req.unwrap()).await
        })
    }
}

impl<Ev> fmt::Debug for RequestBuilder<Ev> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Debug::fmt(&self.req, f)
    }
}
