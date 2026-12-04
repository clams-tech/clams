#![doc = r" NWC error type."]
use clams_source::nwc::{DecodeError, MAX_RELAYS, RelayEndpointError};
use nostr::error::Error as NostrError;

#[doc = r" Closed preparation and authorization failures with no secret or payload data."]
#[non_exhaustive]
#[derive(Debug, thiserror::Error)]
pub enum NwcError {
    #[doc = r" The pairing string is not one `nostr+walletconnect` URI with exactly one secret."]
    #[error(
        "NWC pairing string must be nostr+walletconnect://<service-public-key>?relay=<wss-url>&secret=<client-secret>; copy it again from the wallet"
    )]
    InvalidPairing,
    #[doc = r" The pairing string names a relay outside the WSS endpoint profile."]
    #[error("NWC pairing string names an invalid relay; relays must be wss:// URLs")]
    PairingRelay(#[source] RelayEndpointError),
    #[doc = r" The pairing string names no relay, too many relays, or one relay twice."]
    #[error("NWC pairing string must name between 1 and {MAX_RELAYS} distinct relays")]
    PairingRelayCount,
    #[doc = r" The configured service key is not one canonical lowercase x-only key."]
    #[error("invalid NWC wallet-service public key")]
    InvalidServicePublicKey,
    #[doc = r" The configured service key could not be parsed or is not a valid x-only key."]
    #[error("unparseable NWC wallet-service public key")]
    ServicePublicKey(#[source] NostrError),
    #[doc = r" The runtime client secret is not one canonical lowercase secret key."]
    #[error("invalid NWC client secret")]
    InvalidClientSecret,
    #[doc = r" The runtime client secret is not a valid secret key."]
    #[error("unparseable NWC client secret")]
    ClientSecret(#[source] NostrError),
    #[doc = r" A supplied Unix timestamp is zero or outside the supported interval."]
    #[error("invalid NWC timestamp")]
    InvalidTime,
    #[doc = r" Adding a checked lifetime exceeded the timestamp domain."]
    #[error("NWC timestamp overflow")]
    TimeOverflow,
    #[doc = r" Runtime credentials do not belong to the authorized client key."]
    #[error("NWC credential does not match authorized connection")]
    CredentialMismatch,
    #[doc = r" Info event or response came from another configured connection or bootstrap."]
    #[error("NWC bootstrap binding mismatch")]
    BindingMismatch,
    #[doc = r" The authorization has not started or has expired."]
    #[error("NWC read-only authorization is not current")]
    AuthorizationExpired,
    #[doc = r" The closed source request could not be encoded."]
    #[error("failed to encode NWC request")]
    RequestEncoding(#[source] serde_json::Error),
    #[doc = r" Encoded request plaintext exceeded the source boundary."]
    #[error("NWC request exceeds plaintext byte limit")]
    RequestTooLarge,
    #[doc = r" Native NIP-44 v2 encryption failed."]
    #[error("failed to encrypt NWC request")]
    Encryption(#[source] NostrError),
    #[doc = r" Static NWC request tags could not be represented by the native event API."]
    #[error("failed to construct NWC request event")]
    EventConstruction(#[source] NostrError),
    #[doc = r" Native NIP-01 event signing failed."]
    #[error("failed to sign NWC request")]
    Signing(#[source] NostrError),
    #[doc = r" The signed request event could not be serialized."]
    #[error("failed to serialize signed NWC request")]
    EventEncoding(#[source] serde_json::Error),
    #[doc = r" Authorization requires an successful `get_info` response."]
    #[error("NWC authorization requires successful get_info")]
    GetInfoRequired,
    #[doc = r" The decrypted `get_info` response failed source decoding."]
    #[error("NWC get_info response could not be decoded")]
    GetInfoDecode(#[source] DecodeError),
    #[doc = r" The wallet reported a network Clams does not account for."]
    #[error("NWC wallet reported an unsupported Bitcoin network")]
    UnsupportedNetwork,
    #[doc = r" A required read method was absent from the connection declaration."]
    #[error("NWC connection is missing a required read method")]
    MissingRequiredMethod,
    #[doc = r" The connection declared a method outside the reviewed read-only set."]
    #[error("NWC connection declares unsupported method authority")]
    UnsupportedMethodAuthority,
}

impl PartialEq for NwcError {
    fn eq(&self, other: &Self) -> bool {
        std::mem::discriminant(self) == std::mem::discriminant(other)
    }
}

impl Eq for NwcError {}
