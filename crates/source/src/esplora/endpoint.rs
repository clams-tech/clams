#![doc = "Validated Esplora endpoint."]
use crate::Cause;
use std::fmt;

use url::Url;

#[doc = r" Maximum UTF-8 length of a canonical Esplora endpoint URL."]
pub const MAX_ESPLORA_ENDPOINT_BYTES: usize = 8192;

#[doc = r" Credential-free, bounded Esplora HTTP(S) API root and optional path prefix."]
#[derive(Clone, Eq, PartialEq)]
pub struct EsploraEndpoint(String);

impl EsploraEndpoint {
    #[doc = r" Parse and canonicalize a bounded Esplora API root URL."]
    #[doc = r""]
    #[doc = r" Accepts HTTPS, or HTTP for a literal loopback IP or an onion host requiring a proxy. A path prefix is"]
    #[doc = r" retained as a directory, and omitted scheme ports use their standard"]
    #[doc = r" effective port. Userinfo, query, and fragment are rejected. URL parsing"]
    #[doc = r" canonicalizes the host, effective port, and path; both input and canonical"]
    #[doc = r" UTF-8 forms are bounded."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" Returns [`EsploraEndpointError`] when the URL is blank, oversized,"]
    #[doc = r" missing a host or effective port, has port zero, exceeds the input or"]
    #[doc = r" canonical byte bound, uses an unsupported scheme, includes credentials,"]
    #[doc = r" query, or fragment, or uses cleartext HTTP to a host other than a literal loopback IP or an onion target."]
    pub fn parse(value: &str) -> Result<Self, EsploraEndpointError> {
        if value.len() > MAX_ESPLORA_ENDPOINT_BYTES {
            return Err(EsploraEndpointError::InvalidEndpoint(Cause::Rejected));
        }
        let trimmed = value.trim();
        if trimmed.is_empty() {
            return Err(EsploraEndpointError::InvalidEndpoint(Cause::Rejected));
        }
        let mut url = Url::parse(trimmed)
            .map_err(|error| EsploraEndpointError::InvalidEndpoint(Cause::from(error)))?;
        let host = url
            .host_str()
            .ok_or(EsploraEndpointError::InvalidEndpoint(Cause::Rejected))?;
        let loopback = crate::host_endpoint::is_loopback_literal(host)
            .map_err(EsploraEndpointError::InvalidEndpoint)?;
        match url.scheme() {
            "https" => {}
            "http" if loopback || crate::proxy::is_onion(host) => {}
            _ => return Err(EsploraEndpointError::InvalidEndpoint(Cause::Rejected)),
        }
        if !url.username().is_empty()
            || url.password().is_some()
            || url.query().is_some()
            || url.fragment().is_some()
        {
            return Err(EsploraEndpointError::InvalidEndpoint(Cause::Rejected));
        }
        url.port_or_known_default()
            .filter(|port| *port != 0)
            .ok_or(EsploraEndpointError::InvalidEndpoint(Cause::Rejected))?;
        if !url.path().ends_with('/') {
            let path = format!("{}/", url.path());
            url.set_path(&path);
        }
        let canonical = url.to_string();
        if canonical.len() > MAX_ESPLORA_ENDPOINT_BYTES {
            return Err(EsploraEndpointError::InvalidEndpoint(Cause::Rejected));
        }
        Ok(Self(canonical))
    }

    #[doc = r" Canonical API root used for persistence and clients, including its"]
    #[doc = r" directory slash and optional path prefix. A scheme's default port is"]
    #[doc = r" omitted in this representation."]
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Debug for EsploraEndpoint {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("EsploraEndpoint([redacted])")
    }
}

#[doc = r" Safe failure for an Esplora endpoint. The original URL is never retained."]
#[derive(Clone, Copy, Debug, Eq, PartialEq, thiserror::Error)]
pub enum EsploraEndpointError {
    #[doc = r" The URL is missing, oversized, or not a supported Esplora target."]
    #[error("invalid Esplora endpoint: {0}")]
    InvalidEndpoint(Cause),
}
