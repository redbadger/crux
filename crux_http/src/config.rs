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
    /// Returns [`HttpError::InvalidHeaderValue`] if `value` has a byte that is not
    /// visible ASCII, space (SP) or horizontal tab (HTAB). `crux_http` doesn't send a
    /// header value with other bytes, so this method rejects the value immediately.
    pub fn add_header(
        mut self,
        name: impl http::header::IntoHeaderName,
        value: impl AsRef<str>,
    ) -> Result<Self> {
        let invalid = || {
            HttpError::InvalidHeaderValue(
                "the value has a byte that is not visible ASCII, space or horizontal tab"
                    .to_string(),
            )
        };
        let value = HeaderValue::from_bytes(value.as_ref().as_bytes()).map_err(|_| invalid())?;
        // `to_str` accepts only visible ASCII, SP and HTAB. `from_bytes` also accepts
        // bytes above 0x7F, which `into_protocol_request` rejects later.
        value.to_str().map_err(|_| invalid())?;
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
    fn add_header_rejects_a_non_ascii_value() {
        let result = Config::default().add_header("x-name", "Zoë");
        assert!(
            matches!(result, Err(HttpError::InvalidHeaderValue(_))),
            "a value that is not ASCII must return HttpError::InvalidHeaderValue"
        );
    }

    #[test]
    fn add_header_accepts_space_and_tab() {
        let config = Config::default().add_header("x-list", "a, b\tc ~").unwrap();
        let val = config.headers.get("x-list").unwrap();
        assert_eq!(val.to_str().unwrap(), "a, b\tc ~");
    }

    #[test]
    fn add_header_rejects_a_control_character() {
        // HeaderValue::from_bytes rejects control characters (other than tab).
        let result = Config::default().add_header("x-bad", "val\x00ue");
        assert!(
            matches!(result, Err(HttpError::InvalidHeaderValue(_))),
            "invalid header value must return HttpError::InvalidHeaderValue"
        );
    }
}
