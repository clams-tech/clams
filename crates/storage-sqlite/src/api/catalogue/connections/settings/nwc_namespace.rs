#![doc = r" NWC source namespace bound to the service and client keys."]

use super::StorageError;
use bitcoin::secp256k1::XOnlyPublicKey;
use serde::{Deserialize, Deserializer, Serialize};
use std::fmt;

#[doc = r" Exact wallet-service and client namespace for one supported NWC source."]
#[doc = r""]
#[doc = r" Neither key is a Lightning node identity. The client key is part of the"]
#[doc = r" namespace because the service exposes records according to that connection."]
#[doc = r" This identity does not assert economic ownership or cross-client equivalence."]
#[derive(Clone, Eq, Ord, PartialEq, PartialOrd, Serialize)]
pub struct NwcSourceNamespace {
    service_pubkey: XOnlyPublicKey,
    client_pubkey: XOnlyPublicKey,
}

impl NwcSourceNamespace {
    #[doc = r" Constructs an exact namespace from native x-only public keys."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" Rejects invalid curve points."]
    pub fn try_new(
        service_pubkey: [u8; 32],
        client_pubkey: [u8; 32],
    ) -> Result<Self, StorageError> {
        Ok(Self {
            service_pubkey: XOnlyPublicKey::from_slice(&service_pubkey).map_err(
                StorageError::invalid_because("invalid NWC service public key"),
            )?,
            client_pubkey: XOnlyPublicKey::from_slice(&client_pubkey).map_err(
                StorageError::invalid_because("invalid NWC client public key"),
            )?,
        })
    }

    #[doc = r" Returns the exact native wallet-service public key."]
    #[must_use]
    pub fn service_pubkey(&self) -> [u8; 32] {
        self.service_pubkey.serialize()
    }

    #[doc = r" Returns the exact native client public key."]
    #[must_use]
    pub fn client_pubkey(&self) -> [u8; 32] {
        self.client_pubkey.serialize()
    }
}

impl<'de> Deserialize<'de> for NwcSourceNamespace {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        #[derive(Deserialize)]
        #[serde(deny_unknown_fields)]
        struct Wire {
            service_pubkey: XOnlyPublicKey,
            client_pubkey: XOnlyPublicKey,
        }
        let value = Wire::deserialize(deserializer)?;
        Self::try_new(
            value.service_pubkey.serialize(),
            value.client_pubkey.serialize(),
        )
        .map_err(serde::de::Error::custom)
    }
}

impl fmt::Debug for NwcSourceNamespace {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("NwcSourceNamespace")
            .finish_non_exhaustive()
    }
}

