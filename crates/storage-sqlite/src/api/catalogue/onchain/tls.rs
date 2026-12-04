#![doc = "Stored trust choices for encrypted onchain sources."]

use super::{Deserialize, Serialize, StorageError, fmt, invalid};

#[doc = "Maximum stored size of an onchain TLS certificate or its PEM input."]
pub const MAX_ONCHAIN_TLS_BYTES: usize = 64 * 1024;

#[doc = "Endpoint-specific TLS material. Absence uses public roots."]
#[non_exhaustive]
#[derive(Clone, Deserialize, Eq, PartialEq, Serialize)]
pub enum OnchainTls {
    #[doc = "Add the operator-provided DER trust anchor to the public roots."]
    Ca(Vec<u8>),
    #[doc = "Require this exact server certificate from enrollment."]
    Leaf(Vec<u8>),
}

impl OnchainTls {
    #[doc = "Stored setting name without exposing certificate material."]
    #[must_use]
    pub const fn mode(&self) -> &'static str {
        match self {
            Self::Ca(_) => "custom-ca",
            Self::Leaf(_) => "pinned-certificate",
        }
    }

    pub(super) fn validate(&self, url: &str) -> Result<(), StorageError> {
        let (Self::Ca(bytes) | Self::Leaf(bytes)) = self;
        if !url.starts_with("ssl://") && !url.starts_with("https://") {
            return Err(invalid(
                "onchain TLS trust requires an ssl:// or https:// endpoint",
            ));
        }
        if bytes.is_empty() || bytes.len() > MAX_ONCHAIN_TLS_BYTES {
            return Err(invalid(
                "onchain TLS certificate material is empty or exceeds 64 KiB",
            ));
        }
        Ok(())
    }
}

impl fmt::Debug for OnchainTls {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(self.mode())
    }
}
