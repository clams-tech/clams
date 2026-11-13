#![doc = r" Bounded Lightning Node Connect transport using handshake authority only."]

use std::{fmt, net::SocketAddr, sync::Arc, time::Instant};

use bitcoin::secp256k1::PublicKey;
use lnd_rs::transport::mailbox::MailboxTransport;

use clams_source::lnd_rest::Request;

use super::types::{
    GrpcError, GrpcLimits, GrpcMacaroon, LncPairingCredentials, LncPeerExpectation,
};

mod access;
mod fetch;
mod prepare;
pub use access::LncAccess;

#[doc = r" Reusable LNC mailbox session with exact protobuf response capture."]
pub struct LncGrpcClient {
    endpoint: String,
    credentials: LncPairingCredentials,
    expected_native: bool,
    limits: GrpcLimits,
    tls_config: Option<Arc<rustls::ClientConfig>>,
    authority: Arc<()>,
    transport: Option<MailboxTransport>,
    connected: bool,
    authenticated_peer: Option<PublicKey>,
}

#[doc = r" One prepared LNC request whose DNS and RPC work share the same deadline."]
pub struct PreparedLncRequest {
    request: Request,
    deadline: Instant,
    resolved_address: Option<SocketAddr>,
    authority: Arc<()>,
    expectation: LncPeerExpectation,
}

impl fmt::Debug for PreparedLncRequest {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("PreparedLncRequest([redacted])")
    }
}

impl LncGrpcClient {
    #[doc = r" Creates a lazy LNC client bound to the configured mailbox and authority profile."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" Rejects endpoint/credential host disagreement before network access."]
    pub fn new(
        endpoint: &str,
        credentials: LncPairingCredentials,
        expected_native: bool,
        limits: GrpcLimits,
        trust: crate::Trust<'_>,
    ) -> Result<Self, GrpcError> {
        Ok(Self::from_access(LncAccess::new(
            endpoint,
            credentials,
            expected_native,
            limits,
            trust,
        )?))
    }

    #[doc = " Consume locally validated pairing and trust material into a lazy client."]
    #[doc = ""]
    #[doc = " This only assembles local client state; the mailbox remains unopened."]
    #[must_use]
    pub fn from_access(access: LncAccess) -> Self {
        access.inner.into_client()
    }
}

impl LncGrpcClient {
    fn poison(&mut self) {
        self.connected = false;
        self.transport = None;
    }
}

fn handshake_macaroon(
    metadata: &[(String, String)],
    expected_native: bool,
) -> Result<GrpcMacaroon, GrpcError> {
    let [(key, value)] = metadata else {
        return Err(GrpcError::InvalidMacaroon);
    };
    if !key.eq_ignore_ascii_case("macaroon") {
        return Err(GrpcError::InvalidMacaroon);
    }
    let bytes = decode_hex(value)?;
    let profile = if expected_native {
        crate::LndReadProfile::SettlementAndNative
    } else {
        crate::LndReadProfile::SettlementHistory
    };
    GrpcMacaroon::parse_for_profile(&bytes, profile)
}

fn authenticated_peer(transport: &MailboxTransport) -> Result<PublicKey, GrpcError> {
    let encoded = transport
        .remote_key_hex()
        .ok_or(GrpcError::MissingAuthenticatedPeer)?;
    let bytes = decode_hex(&encoded)?;
    if bytes.len() != 33 {
        return Err(GrpcError::MissingAuthenticatedPeer);
    }
    let peer = PublicKey::from_slice(&bytes).or(Err(GrpcError::MissingAuthenticatedPeer))?;
    if peer.serialize().as_slice() != bytes {
        return Err(GrpcError::MissingAuthenticatedPeer);
    }
    Ok(peer)
}

fn decode_hex(value: &str) -> Result<Vec<u8>, GrpcError> {
    if value.is_empty()
        || !value.len().is_multiple_of(2)
        || value.len() > crate::MAX_LND_MACAROON_BYTES.saturating_mul(2)
        || !value.bytes().all(|byte| byte.is_ascii_hexdigit())
    {
        return Err(GrpcError::InvalidMacaroon);
    }
    value
        .as_bytes()
        .as_chunks::<2>()
        .0
        .iter()
        .map(|&[high, low]| {
            let high = hex_nibble(high).ok_or(GrpcError::InvalidMacaroon)?;
            let low = hex_nibble(low).ok_or(GrpcError::InvalidMacaroon)?;
            Ok((high << 4) | low)
        })
        .collect()
}

const fn hex_nibble(value: u8) -> Option<u8> {
    match value {
        b'0'..=b'9' => value.checked_sub(b'0'),
        b'a'..=b'f' => value.checked_sub(b'a' - 10),
        b'A'..=b'F' => value.checked_sub(b'A' - 10),
        _ => None,
    }
}

