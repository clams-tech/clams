#![doc = r" Parsing of the wallet's `nostr+walletconnect` pairing string."]
use crate::{NwcCredential, NwcError, NwcPublicConfig};
use clams_source::nwc::{MAX_RELAYS, RelayEndpoint};
use nostr::types::url::Url;
use std::fmt;
use zeroize::Zeroizing;

const SCHEME: &str = "nostr+walletconnect";

#[doc = r" One parsed pairing string: the wallet service, its relays and the client credential."]
#[doc = r""]
#[doc = r" The client secret is kept only so the application can store it as private"]
#[doc = r" connection material. The diagnostic representation is always redacted."]
pub struct NwcPairing {
    service: NwcPublicConfig,
    relays: Vec<RelayEndpoint>,
    client_pubkey: [u8; 32],
    client_secret: Zeroizing<String>,
}

impl NwcPairing {
    #[doc = r" Parses `nostr+walletconnect://<service-pubkey>?relay=<wss-url>&secret=<hex>`."]
    #[doc = r""]
    #[doc = r" Surrounding whitespace is ignored. Every `relay` parameter is kept in order;"]
    #[doc = r" parameters other than `relay` and `secret` are ignored."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" Rejects another scheme, a missing or repeated secret, an invalid service key"]
    #[doc = r" or secret, an invalid relay, and a relay count outside `1..=MAX_RELAYS` or"]
    #[doc = r" with repeats. No error carries input text."]
    pub fn parse(text: &str) -> Result<Self, NwcError> {
        let url = Url::parse(text.trim()).or(Err(NwcError::InvalidPairing))?;
        if url.scheme() != SCHEME
            || !url.path().trim_matches('/').is_empty()
            || url.fragment().is_some()
        {
            return Err(NwcError::InvalidPairing);
        }
        let service = NwcPublicConfig::new(url.host_str().ok_or(NwcError::InvalidPairing)?)?;
        let mut relays = Vec::new();
        let mut secret = None;
        for (name, value) in url.query_pairs() {
            match name.as_ref() {
                "relay" => {
                    relays.push(RelayEndpoint::parse(&value).map_err(NwcError::PairingRelay)?);
                }
                "secret" if secret.is_none() => secret = Some(Zeroizing::new(value.into_owned())),
                "secret" => return Err(NwcError::InvalidPairing),
                _ => {}
            }
        }
        let client_secret = secret.ok_or(NwcError::InvalidPairing)?;
        let distinct = relays
            .iter()
            .enumerate()
            .all(|(index, relay)| !relays.iter().take(index).any(|prior| prior == relay));
        if relays.is_empty() || relays.len() > MAX_RELAYS || !distinct {
            return Err(NwcError::PairingRelayCount);
        }
        let client_pubkey = NwcCredential::parse_hex(&client_secret)?.client_pubkey();
        Ok(Self {
            service,
            relays,
            client_pubkey,
            client_secret,
        })
    }

    #[doc = r" Wallet-service public key bytes."]
    #[must_use]
    pub fn service_pubkey(&self) -> [u8; 32] {
        self.service.service_pubkey()
    }

    #[doc = r" Client public key derived from the pairing secret."]
    #[must_use]
    pub const fn client_pubkey(&self) -> [u8; 32] {
        self.client_pubkey
    }

    #[doc = r" Relays in the order the pairing string names them."]
    #[must_use]
    pub fn relays(&self) -> &[RelayEndpoint] {
        &self.relays
    }

    #[doc = r" The validated lowercase-hex client secret, for private material storage only."]
    #[must_use]
    pub fn client_secret_hex(&self) -> &str {
        &self.client_secret
    }
}

impl fmt::Debug for NwcPairing {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("NwcPairing(<redacted>)")
    }
}

