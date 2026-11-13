#![doc = "Validated Electrum endpoint."]
use crate::Cause;
use crate::host_endpoint::canonical_host_endpoint;
use std::fmt;

#[doc = r" Maximum UTF-8 length of a canonical Electrum endpoint URL."]
pub const MAX_ELECTRUM_ENDPOINT_BYTES: usize = 8192;

#[doc = r" Credential-free Electrum TCP or TLS root with an explicit port."]
#[derive(Clone, Eq, PartialEq)]
pub struct ElectrumEndpoint(String);

impl ElectrumEndpoint {
    #[doc = r" Parse and canonicalize an Electrum server URL."]
    #[doc = r""]
    #[doc = r" Accepts `tcp://`, `ssl://`, or `tls://`. `tls` is stored as `ssl`."]
    #[doc = r" `tcp://` is allowed for a literal loopback IP or an onion host requiring a proxy. Hosts are lowercased"]
    #[doc = r" for DNS names. Userinfo, query, fragment, and a nonempty path are rejected."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" Returns [`ElectrumEndpointError`] when the URL is blank, oversized,"]
    #[doc = r" missing a host or port, uses an unsupported scheme, includes credentials"]
    #[doc = r" or extra URL parts, or uses cleartext TCP to a host other than a literal loopback IP or an onion target."]
    pub fn parse(value: &str) -> Result<Self, ElectrumEndpointError> {
        let canonical = canonical_host_endpoint(
            value,
            MAX_ELECTRUM_ENDPOINT_BYTES,
            |scheme, host, loopback| match scheme {
                "tcp" if loopback || crate::proxy::is_onion(host) => Some("tcp"),
                "ssl" | "tls" => Some("ssl"),
                _ => None,
            },
        )
        .map_err(ElectrumEndpointError::InvalidEndpoint)?;
        Ok(Self(canonical))
    }

    #[doc = r" Canonical `scheme://host:port` form used for persistence and clients."]
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Debug for ElectrumEndpoint {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("ElectrumEndpoint([redacted])")
    }
}

#[doc = r" Safe failure for an Electrum endpoint. The original URL is never retained."]
#[derive(Clone, Copy, Debug, Eq, PartialEq, thiserror::Error)]
pub enum ElectrumEndpointError {
    #[doc = r" The URL is missing, oversized, or not a supported Electrum target."]
    #[error("invalid Electrum endpoint: {0}")]
    InvalidEndpoint(Cause),
}
