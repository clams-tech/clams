#![doc = r" NWC info event, prepared authority and response record types."]
use clams_source::nwc::{DecodeError, DecodedResponse, Request};
use clams_source::nwc::{EventRecord, NwcNetwork};
use std::fmt;

#[doc = r" Relay-delivered kind-13194 info event that negotiates NIP-44 v2."]
pub struct InfoEvent {
    pub(crate) event: EventRecord,
    pub(crate) observed_at: u64,
    pub(crate) service_pubkey: [u8; 32],
}

#[doc = r" Exact authority bound into one prepared request."]
#[doc = r""]
#[doc = r" This discriminator is archival provenance. It is not itself an authority"]
#[doc = r" capability and cannot be used to reconstruct or re-sign a request."]
#[non_exhaustive]
#[derive(Clone, Copy, Eq, PartialEq)]
pub enum PreparedAuthority {
    #[doc = r" A bootstrap request bound to one delivered kind-13194 info event."]
    Bootstrap {
        #[doc = r" Delivered kind-13194 event identifier."]
        info_event_id: [u8; 32],
    },
    #[doc = r" A read request bound to one exact authorization interval."]
    Authorized {
        #[doc = r" Selected delivered kind-13194 event identifier."]
        info_event_id: [u8; 32],
        #[doc = r" Decrypted `get_info` response event identifier."]
        get_info_response_id: [u8; 32],
        #[doc = r" Inclusive authorization start second."]
        authorized_at: u64,
        #[doc = r" Inclusive authorization end second."]
        expires_at: u64,
    },
}

impl PreparedAuthority {
    pub(crate) const fn info_event_id(self) -> [u8; 32] {
        match self {
            Self::Bootstrap { info_event_id } | Self::Authorized { info_event_id, .. } => {
                info_event_id
            }
        }
    }
}

impl fmt::Debug for PreparedAuthority {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Bootstrap { .. } => formatter.write_str("Bootstrap(<redacted>)"),
            Self::Authorized { .. } => formatter.write_str("Authorized(<redacted>)"),
        }
    }
}

impl InfoEvent {
    #[doc = r" Exact signed info event as delivered."]
    #[must_use]
    pub const fn event(&self) -> &EventRecord {
        &self.event
    }

    #[doc = r" Caller-supplied observation second."]
    #[must_use]
    pub const fn observed_at(&self) -> u64 {
        self.observed_at
    }

    #[cfg(feature = "relay")]
    pub(crate) fn copy_for_bootstrap(&self) -> Self {
        Self {
            event: self.event.clone(),
            observed_at: self.observed_at,
            service_pubkey: self.service_pubkey,
        }
    }
}

impl fmt::Debug for InfoEvent {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("InfoEvent")
            .field("observed_at", &self.observed_at)
            .finish_non_exhaustive()
    }
}

#[doc = r" One effectfully encrypted and signed closed NWC request."]
pub struct PreparedRequest {
    pub(crate) request: Request,
    pub(crate) plaintext: Vec<u8>,
    pub(crate) event: EventRecord,
    pub(crate) service_pubkey: [u8; 32],
    pub(crate) client_pubkey: [u8; 32],
    pub(crate) authority: PreparedAuthority,
    pub(crate) expires_at: u64,
}

impl PreparedRequest {
    #[doc = r" Closed source request bound into the ciphertext."]
    #[must_use]
    pub const fn request(&self) -> &Request {
        &self.request
    }

    #[doc = r" Exact request plaintext before encryption."]
    #[must_use]
    pub fn plaintext(&self) -> &[u8] {
        &self.plaintext
    }

    #[doc = r" Exact signed request event for relay publication and archival."]
    #[must_use]
    pub const fn event(&self) -> &EventRecord {
        &self.event
    }

    #[doc = r" Service public key to which this request was encrypted."]
    #[must_use]
    pub const fn service_pubkey(&self) -> [u8; 32] {
        self.service_pubkey
    }

    #[doc = r" Client public key that signed this request."]
    #[must_use]
    pub const fn client_pubkey(&self) -> [u8; 32] {
        self.client_pubkey
    }

    #[doc = r" Exact bootstrap or authorized-read provenance bound during preparation."]
    #[must_use]
    pub const fn authority(&self) -> PreparedAuthority {
        self.authority
    }

    #[doc = r" Signed request creation second."]
    #[must_use]
    pub const fn created_at(&self) -> u64 {
        self.event.created_at()
    }

    #[doc = r" Signed request event identifier."]
    #[must_use]
    pub const fn event_id(&self) -> [u8; 32] {
        self.event.event_id()
    }

    #[doc = r" Inclusive request expiration second."]
    #[must_use]
    pub const fn expires_at(&self) -> u64 {
        self.expires_at
    }
}

impl fmt::Debug for PreparedRequest {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("PreparedRequest")
            .field("method", &self.request.method())
            .field("expires_at", &self.expires_at)
            .finish_non_exhaustive()
    }
}

#[doc = r" Decrypted NIP-44 response with exact plaintext retained before decoding."]
pub struct DecryptedResponse {
    pub(crate) request: Request,
    pub(crate) event: EventRecord,
    pub(crate) plaintext: Vec<u8>,
    pub(crate) decoded: Result<DecodedResponse, DecodeError>,
    pub(crate) request_event_id: [u8; 32],
    pub(crate) info_event_id: [u8; 32],
    pub(crate) service_pubkey: [u8; 32],
    pub(crate) client_pubkey: [u8; 32],
    pub(crate) received_at: u64,
}

impl DecryptedResponse {
    #[doc = r" Closed request whose exact ID and method the response answers."]
    #[must_use]
    pub const fn request(&self) -> &Request {
        &self.request
    }

    #[doc = r" Exact signed response event as delivered."]
    #[must_use]
    pub const fn event(&self) -> &EventRecord {
        &self.event
    }

    #[doc = r" Exact decrypted plaintext bytes."]
    #[must_use]
    pub fn plaintext(&self) -> &[u8] {
        &self.plaintext
    }

    #[doc = r" Source decode result. Failure preserves this response as malformed record."]
    #[must_use]
    pub const fn decoded(&self) -> &Result<DecodedResponse, DecodeError> {
        &self.decoded
    }

    #[doc = r" Exact request event identifier from the mandatory response `e` tag."]
    #[must_use]
    pub const fn request_event_id(&self) -> [u8; 32] {
        self.request_event_id
    }

    #[doc = r" Caller-supplied receipt second used for expiration checks."]
    #[must_use]
    pub const fn received_at(&self) -> u64 {
        self.received_at
    }
}

impl fmt::Debug for DecryptedResponse {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("DecryptedResponse")
            .field("method", &self.request.method())
            .field("received_at", &self.received_at)
            .field("decoded", &self.decoded.is_ok())
            .finish_non_exhaustive()
    }
}

pub(crate) const fn source_network(network: &clams_source::nwc::Network) -> Option<NwcNetwork> {
    match network {
        clams_source::nwc::Network::Mainnet => Some(NwcNetwork::Mainnet),
        clams_source::nwc::Network::Testnet => Some(NwcNetwork::Testnet),
        clams_source::nwc::Network::Signet => Some(NwcNetwork::Signet),
        clams_source::nwc::Network::Regtest => Some(NwcNetwork::Regtest),
        clams_source::nwc::Network::Unsupported(_) => None,
    }
}
