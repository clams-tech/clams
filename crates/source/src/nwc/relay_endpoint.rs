#![doc = r" Pure canonical relay endpoint validation without network effects."]

use serde::{Deserialize, Deserializer, Serialize, Serializer};
use std::fmt;
use url::Url;

const MAX_ENDPOINT_BYTES: usize = 2048;

#[doc = r" Relay URL outside the strict production endpoint profile."]
#[non_exhaustive]
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum RelayEndpointError {
    #[doc = r" Relay URL is outside the strict WSS profile."]
    #[error("invalid NWC relay endpoint")]
    InvalidEndpoint,
    #[doc = r" Relay URL is not syntactically valid."]
    #[error("malformed NWC relay endpoint: {0}")]
    Malformed(String),
}

#[doc = r" One canonical WSS relay endpoint without embedded credentials or query data."]
#[derive(Clone, PartialEq, Eq)]
pub struct RelayEndpoint {
    url: String,
    host: String,
    port: u16,
}

impl RelayEndpoint {
    #[doc = r" Parses the strict production relay endpoint profile."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" Rejects non-WSS URLs, embedded credentials, queries, fragments, absent"]
    #[doc = r" hosts, and representations longer than 2,048 bytes."]
    pub fn parse(value: &str) -> Result<Self, RelayEndpointError> {
        if value.is_empty() || value.len() > MAX_ENDPOINT_BYTES {
            return Err(RelayEndpointError::InvalidEndpoint);
        }
        let mut parsed =
            Url::parse(value).map_err(|error| RelayEndpointError::Malformed(error.to_string()))?;
        if parsed.scheme() != "wss"
            || parsed.cannot_be_a_base()
            || !parsed.username().is_empty()
            || parsed.password().is_some()
            || parsed.query().is_some()
            || parsed.fragment().is_some()
        {
            return Err(RelayEndpointError::InvalidEndpoint);
        }
        let host = parsed
            .host_str()
            .ok_or(RelayEndpointError::InvalidEndpoint)?
            .to_owned();
        let port = parsed
            .port_or_known_default()
            .ok_or(RelayEndpointError::InvalidEndpoint)?;
        if parsed.port() == Some(443) {
            parsed
                .set_port(None)
                .map_err(|()| RelayEndpointError::InvalidEndpoint)?;
        }
        let url = parsed.to_string();
        if url.len() > MAX_ENDPOINT_BYTES {
            return Err(RelayEndpointError::InvalidEndpoint);
        }
        Ok(Self { url, host, port })
    }

    #[doc = r" Canonical WSS URL."]
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.url
    }

    #[doc = r" Canonical relay host."]
    #[must_use]
    pub fn host(&self) -> &str {
        &self.host
    }

    #[doc = r" Relay port, defaulting to 443."]
    #[must_use]
    pub const fn port(&self) -> u16 {
        self.port
    }
}

impl fmt::Debug for RelayEndpoint {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("RelayEndpoint")
            .field("scheme", &"wss")
            .field("host", &self.host)
            .field("port", &self.port)
            .finish_non_exhaustive()
    }
}

impl Serialize for RelayEndpoint {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(&self.url)
    }
}

impl<'de> Deserialize<'de> for RelayEndpoint {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let value = String::deserialize(deserializer)?;
        Self::parse(&value).map_err(serde::de::Error::custom)
    }
}
