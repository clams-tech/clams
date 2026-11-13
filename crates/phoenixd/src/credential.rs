#![doc = r" Limited-access phoenixd password and its authorization header."]
use std::fmt;

use base64::{Engine as _, engine::general_purpose::STANDARD};
use reqwest::header::HeaderValue;

use crate::{Error, MAX_PASSWORD_BYTES};

#[doc = r" Runtime-only Basic credential asserted by its caller to be limited access."]
#[doc = r""]
#[doc = r" Phoenixd accepts the same read endpoints with either its full-access or"]
#[doc = r" limited-access password and exposes no scope introspection. Construction is"]
#[doc = r" therefore an explicit caller assertion, not a transport-side verification."]
#[doc = r" The password is never exposed by this type."]
pub struct AssertedLimitedAccessCredential {
    authorization: HeaderValue,
}

impl AssertedLimitedAccessCredential {
    #[doc = r" Build an authorization value from an already loaded Phoenixd password."]
    #[doc = r""]
    #[doc = r" Phoenixd passwords are arbitrary text rather than necessarily hex. Its"]
    #[doc = r" `--http-password-limited-access-file` reader trims surrounding"]
    #[doc = r" whitespace before supplying the value; callers reading that format must"]
    #[doc = r" apply the same normalization before this constructor."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" Rejects empty, over-limit, or line-breaking values."]
    pub fn new(password: &str) -> Result<Self, Error> {
        if password.is_empty()
            || password.len() > MAX_PASSWORD_BYTES
            || password.chars().any(char::is_control)
        {
            return Err(Error::InvalidCredential);
        }
        let encoded = STANDARD.encode([b"phoenix-cli:".as_slice(), password.as_bytes()].concat());
        let mut authorization = HeaderValue::from_str(&format!("Basic {encoded}"))
            .map_err(clams_http::Error::credential)?;
        authorization.set_sensitive(true);
        Ok(Self { authorization })
    }

    pub(crate) fn authorization(&self) -> HeaderValue {
        self.authorization.clone()
    }
}

impl fmt::Debug for AssertedLimitedAccessCredential {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("AssertedLimitedAccessCredential([redacted])")
    }
}
