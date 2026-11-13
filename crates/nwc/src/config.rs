#![doc = r" Public NWC service key and runtime client credential."]
use crate::NwcError;
use nostr::key::{Keys, PublicKey, SecretKey};
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use std::fmt;
use zeroize::Zeroizing;

#[doc = r" Persistable nonsecret half of one NWC connection."]
#[doc = r""]
#[doc = r" Applications store their own secret reference separately and construct an"]
#[doc = r" [`NwcCredential`] only for the live session. The wallet-service key is"]
#[doc = r" serialized as canonical lowercase hex."]
#[derive(Clone, PartialEq, Eq)]
pub struct NwcPublicConfig {
    service_pubkey: PublicKey,
}

impl NwcPublicConfig {
    #[doc = r" Constructs checked public connection configuration."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" Rejects noncanonical or invalid x-only service keys."]
    pub fn new(service_pubkey_hex: &str) -> Result<Self, NwcError> {
        let service_pubkey = canonical_public_key(service_pubkey_hex)?;
        Ok(Self { service_pubkey })
    }

    #[doc = r" Configured wallet-service public key bytes."]
    #[must_use]
    pub fn service_pubkey(&self) -> [u8; 32] {
        self.service_pubkey.to_bytes()
    }

    pub(crate) const fn native_service_pubkey(&self) -> PublicKey {
        self.service_pubkey
    }
}

impl fmt::Debug for NwcPublicConfig {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("NwcPublicConfig")
            .finish_non_exhaustive()
    }
}

#[derive(Serialize, Deserialize)]
struct PublicConfigWire {
    service_pubkey: String,
}

impl Serialize for NwcPublicConfig {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        PublicConfigWire {
            service_pubkey: self.service_pubkey.to_hex(),
        }
        .serialize(serializer)
    }
}

impl<'de> Deserialize<'de> for NwcPublicConfig {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let wire = PublicConfigWire::deserialize(deserializer)?;
        Self::new(&wire.service_pubkey).map_err(serde::de::Error::custom)
    }
}

#[doc = r" Runtime-only NWC client secret used only by closed preparation/decryption APIs."]
#[doc = r""]
#[doc = r" This type has no clone, serialization, signing, encryption, or raw-key"]
#[doc = r" accessor. Its diagnostic representation is always redacted."]
pub struct NwcCredential {
    keys: Keys,
}

impl NwcCredential {
    #[doc = r" Parses the URI's exact 32-byte lowercase-hex client secret."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" Rejects other encodings, uppercase text, zero, and invalid scalars."]
    pub fn parse_hex(secret_hex: &str) -> Result<Self, NwcError> {
        if !is_lower_hex_64(secret_hex) {
            return Err(NwcError::InvalidClientSecret);
        }
        let mut bytes = Zeroizing::new([0_u8; 32]);
        decode_hex(secret_hex.as_bytes(), &mut bytes).ok_or(NwcError::InvalidClientSecret)?;
        let secret_key = SecretKey::from_slice(bytes.as_ref()).map_err(NwcError::ClientSecret)?;
        Ok(Self {
            keys: Keys::new(secret_key),
        })
    }

    #[doc = r" Derived client public key bytes used for response subscriptions."]
    #[must_use]
    pub fn client_pubkey(&self) -> [u8; 32] {
        self.keys.public_key().to_bytes()
    }

    pub(crate) const fn keys(&self) -> &Keys {
        &self.keys
    }
}

impl fmt::Debug for NwcCredential {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("NwcCredential([redacted])")
    }
}

fn canonical_public_key(value: &str) -> Result<PublicKey, NwcError> {
    if !is_lower_hex_64(value) {
        return Err(NwcError::InvalidServicePublicKey);
    }
    let key = PublicKey::from_hex(value).map_err(NwcError::ServicePublicKey)?;
    key.xonly().map_err(NwcError::ServicePublicKey)?;
    Ok(key)
}

fn is_lower_hex_64(value: &str) -> bool {
    value.len() == 64
        && value
            .bytes()
            .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
}

fn decode_hex(input: &[u8], output: &mut [u8; 32]) -> Option<()> {
    for (output, pair) in output.iter_mut().zip(input.as_chunks::<2>().0) {
        let [high, low] = *pair;
        *output = (hex_digit(high)? << 4) | hex_digit(low)?;
    }
    Some(())
}

const fn hex_digit(value: u8) -> Option<u8> {
    match value {
        b'0'..=b'9' => value.checked_sub(b'0'),
        b'a'..=b'f' => value.checked_sub(b'a' - 10),
        _ => None,
    }
}
