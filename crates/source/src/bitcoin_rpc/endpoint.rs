#![doc = "Validated Bitcoin Core RPC endpoint."]
use crate::Cause;
use crate::host_endpoint::canonical_host_endpoint;
use std::fmt;

#[doc = r" Maximum UTF-8 length of a canonical Bitcoin Core RPC URL."]
pub const MAX_BITCOIN_RPC_ENDPOINT_BYTES: usize = 8192;
#[doc = r" Maximum UTF-8 length of a cookie-file path stored in catalogue settings."]
pub const MAX_BITCOIN_RPC_COOKIE_PATH_BYTES: usize = 4096;

#[doc = r" Credential-free Bitcoin Core HTTP(S) JSON-RPC root with an explicit port."]
#[derive(Clone, Eq, PartialEq)]
pub struct BitcoinRpcEndpoint(String);

impl BitcoinRpcEndpoint {
    #[doc = r" Parse and canonicalize a Bitcoin Core RPC URL."]
    #[doc = r""]
    #[doc = r" Accepts HTTPS, or HTTP for a literal loopback IP or an onion host requiring a proxy."]
    #[doc = r" Userinfo, query, fragment, and a nonempty path are rejected."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" Returns [`BitcoinRpcEndpointError`] when the URL is blank, oversized,"]
    #[doc = r" missing a host or port, uses an unsupported scheme, includes credentials"]
    #[doc = r" or extra URL parts, or uses cleartext HTTP to a host other than a literal loopback IP or an onion target."]
    pub fn parse(value: &str) -> Result<Self, BitcoinRpcEndpointError> {
        let canonical = canonical_host_endpoint(
            value,
            MAX_BITCOIN_RPC_ENDPOINT_BYTES,
            |scheme, host, loopback| match scheme {
                "https" => Some("https"),
                "http" if loopback || crate::proxy::is_onion(host) => Some("http"),
                _ => None,
            },
        )
        .map_err(BitcoinRpcEndpointError::InvalidEndpoint)?;
        Ok(Self(canonical))
    }

    #[doc = r" Canonical `scheme://host:port` form used for persistence and clients."]
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Debug for BitcoinRpcEndpoint {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("BitcoinRpcEndpoint([redacted])")
    }
}

#[doc = r" Safe failure for a Bitcoin Core RPC endpoint. The original URL is never retained."]
#[derive(Clone, Copy, Debug, Eq, PartialEq, thiserror::Error)]
pub enum BitcoinRpcEndpointError {
    #[doc = r" The URL is missing, oversized, or not a supported Bitcoin Core RPC target."]
    #[error("invalid Bitcoin Core RPC endpoint: {0}")]
    InvalidEndpoint(Cause),
}
