//! Configuration for `HttpClient`s.

use http::{HeaderMap, HeaderValue};
use std::fmt::Debug;
use url::Url;

use crate::{HttpError, Result};

/// Configuration for `crux_http::Http`s and their underlying HTTP client.
#[non_exhaustive]
#[derive(Clone, Debug, Default)]
pub struct Config {
    /// The base URL for a client. All request URLs will be relative to this URL.
    ///
    /// Note: a trailing slash is significant.
    /// Without it, the last path component is considered to be a "file" name
    /// to be removed to get at the "directory" that is used as the base.
    pub base_url: Option<Url>,
    /// Headers to be applied to every request made by this client.
    pub headers: HeaderMap,
}

impl Config {
    /// Construct new empty config.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }
}

impl Config {
    /// Adds a header to be added to every request by this config.
    ///
    /// Default: No extra headers.
    ///
    /// # Errors
    /// Returns [`HttpError::InvalidHeaderValue`] if `value` contains a control character
    /// (a byte below 0x20 other than tab, or 0x7F).
    ///
    /// This method accepts a value with bytes above 0x7F, but `crux_http` doesn't send
    /// it. Each request that uses this config then fails with
    /// [`HttpError::InvalidHeaderValue`], unless the request sets its own value for the
    /// header.
    pub fn add_header(
        mut self,
        name: impl http::header::IntoHeaderName,
        value: impl AsRef<str>,
    ) -> Result<Self> {
        let value = HeaderValue::from_bytes(value.as_ref().as_bytes()).map_err(|_| {
            HttpError::InvalidHeaderValue("the value contains a control character".to_string())
        })?;
        self.headers.append(name, value);
        Ok(self)
    }

    /// Sets the base URL for this config.
    #[must_use]
    pub fn set_base_url(mut self, base: Url) -> Self {
        self.base_url = Some(base);
        self
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn add_header_stores_valid_value() {
        let config = Config::default().add_header("x-api-key", "secret").unwrap();
        let val = config.headers.get("x-api-key").unwrap();
        assert_eq!(val.to_str().unwrap(), "secret");
    }

    #[test]
    fn add_header_called_twice_preserves_both_values() {
        let config = Config::default()
            .add_header("accept", "text/html")
            .unwrap()
            .add_header("accept", "application/json")
            .unwrap();
        let values: Vec<&str> = config
            .headers
            .get_all("accept")
            .iter()
            .map(|v| v.to_str().unwrap())
            .collect();
        assert_eq!(values, ["text/html", "application/json"]);
    }

    #[test]
    fn add_header_accepts_a_non_ascii_value() {
        let config = Config::default().add_header("x-name", "Zoë").unwrap();
        let val = config.headers.get("x-name").unwrap();
        assert_eq!(val.as_bytes(), "Zoë".as_bytes());
    }

    #[test]
    fn add_header_rejects_invalid_value() {
        // HeaderValue::from_bytes rejects control characters (other than tab).
        let result = Config::default().add_header("x-bad", "val\x00ue");
        assert!(
            matches!(result, Err(HttpError::InvalidHeaderValue(_))),
            "invalid header value must return HttpError::InvalidHeaderValue"
        );
    }
}
