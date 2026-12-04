#![doc = " Public endpoint, credential, limit, error, and response types."]

use std::{fmt, time::Duration};

use crate::MAX_RESPONSE_BYTES;
use bitcoin::secp256k1::PublicKey;
use clams_source::lnd_rest::Request;
use reqwest::Url;

use super::failure::Failure;

mod credentials;
pub(crate) use credentials::canonical_lnc_server_host;
pub use credentials::{GrpcMacaroon, LncPairingCredentials};

#[doc = " A user-selected LND gRPC origin. Debug output never exposes its address."]
#[doc = ""]
#[doc = " The stored address is always in canonical URL form: lowercase host,"]
#[doc = " compressed IPv6 in brackets, and an explicit port."]
#[derive(Clone)]
pub struct GrpcEndpoint {
    address: String,
}

impl GrpcEndpoint {
    #[doc = " Validate an HTTPS gRPC origin, or HTTP for a `.onion` service, with an explicit port."]
    #[doc = ""]
    #[doc = " The host is retained in canonical form, so an IPv6 host such as"]
    #[doc = " `[0:0:0:0:0:0:0:1]` is stored as `https://[::1]:10009`."]
    #[doc = ""]
    #[doc = " # Errors"]
    #[doc = " Rejects credentials, paths, queries, fragments, missing hosts or"]
    #[doc = " ports, and cleartext HTTP for non-onion hosts."]
    pub fn parse(value: &str) -> Result<Self, GrpcError> {
        let (scheme, explicit_port) = explicit_scheme_and_port(value)?;
        let address = canonical_address(value, scheme, explicit_port)?;
        Ok(Self { address })
    }

    #[doc = " Canonical gRPC origin address with an explicit port."]
    #[must_use]
    pub fn address(&self) -> &str {
        &self.address
    }
}

fn explicit_scheme_and_port(value: &str) -> Result<(&'static str, u16), GrpcError> {
    let uri: tonic::codegen::http::Uri = value.parse().map_err(Failure::Uri)?;
    let explicit_port = uri
        .authority()
        .and_then(tonic::codegen::http::uri::Authority::port_u16)
        .filter(|port| *port != 0)
        .ok_or(GrpcError::InvalidEndpoint)?;
    let scheme = match uri.scheme_str() {
        Some("https") => "https",
        Some("http") => "http",
        _ => return Err(GrpcError::InvalidEndpoint),
    };
    Ok((scheme, explicit_port))
}

fn canonical_address(
    value: &str,
    scheme: &'static str,
    explicit_port: u16,
) -> Result<String, GrpcError> {
    let url = Url::parse(value).map_err(Failure::Url)?;
    if url.scheme() != scheme
        || !url.username().is_empty()
        || url.password().is_some()
        || url.query().is_some()
        || url.fragment().is_some()
        || !matches!(url.path(), "" | "/")
    {
        return Err(GrpcError::InvalidEndpoint);
    }
    let host = url.host().ok_or(GrpcError::InvalidEndpoint)?;
    if scheme == "http" && !url.host_str().is_some_and(crate::is_onion_host) {
        return Err(GrpcError::InvalidEndpoint);
    }
    Ok(format!("{scheme}://{host}:{explicit_port}"))
}

impl fmt::Debug for GrpcEndpoint {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("GrpcEndpoint([redacted])")
    }
}

#[doc = " Finite per-call deadline and response body bounds."]
#[derive(Clone, Copy, Debug)]
pub struct GrpcLimits {
    deadline: Duration,
    max_response_bytes: usize,
}

impl GrpcLimits {
    #[doc = " Set the total call deadline and maximum decoded response size."]
    #[doc = ""]
    #[doc = " # Errors"]
    #[doc = " Rejects a zero deadline or a body bound outside"]
    #[doc = " `1..=MAX_RESPONSE_BYTES`."]
    pub const fn new(deadline: Duration, max_response_bytes: usize) -> Result<Self, GrpcError> {
        if deadline.is_zero() || max_response_bytes == 0 || max_response_bytes > MAX_RESPONSE_BYTES
        {
            return Err(GrpcError::InvalidLimits);
        }
        Ok(Self {
            deadline,
            max_response_bytes,
        })
    }

    #[doc = " Total time allowed for one call, including channel setup."]
    #[must_use]
    pub const fn deadline(self) -> Duration {
        self.deadline
    }

    #[doc = " Maximum protobuf response size accepted from the node."]
    #[must_use]
    pub const fn max_response_bytes(self) -> usize {
        self.max_response_bytes
    }
}

#[doc = " Closed failures that never retain endpoint, credential, request, or body"]
#[doc = " content."]
#[non_exhaustive]
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
pub enum GrpcError {
    #[doc = " Invalid gRPC origin."]
    #[error("invalid LND gRPC endpoint")]
    InvalidEndpoint,
    #[doc = " An onion gRPC endpoint was requested without an explicit `SOCKS5h` Tor proxy."]
    #[error("LND gRPC onion endpoint requires an explicit SOCKS5h Tor proxy")]
    TorProxyRequired,
    #[doc = " Invalid call deadline or response bound."]
    #[error("invalid LND gRPC request limits")]
    InvalidLimits,
    #[doc = " Empty, oversized, or malformed credential."]
    #[error("invalid LND gRPC macaroon")]
    InvalidMacaroon,
    #[doc = " Well-formed credential that is not read-only or misses a profile method."]
    #[error(transparent)]
    MacaroonAuthority(crate::LndAuthorityError),
    #[doc = " Pairing export is missing a required field or exceeds its safe bound."]
    #[error("invalid LND LNC pairing credentials")]
    InvalidLncCredentials,
    #[doc = " Prepared LNC work was not created by this client instance."]
    #[error("prepared LND LNC request does not belong to this client")]
    PreparedRequestMismatch,
    #[doc = " Prepared direct-gRPC work was not created by this client instance."]
    #[error("prepared LND gRPC request does not belong to this client")]
    PreparedGrpcRequestMismatch,
    #[doc = " The request did not have a valid bootstrap or pinned peer expectation."]
    #[error("invalid LND LNC peer expectation")]
    InvalidPeerExpectation,
    #[doc = " The authenticated Noise peer did not match the durable expected peer."]
    #[error("LND LNC authenticated peer did not match the expected peer")]
    AuthenticatedPeerMismatch,
    #[doc = " The transport did not expose one canonical compressed Noise peer."]
    #[error("LND LNC authenticated peer was unavailable")]
    MissingAuthenticatedPeer,
    #[doc = " Explicit CA bundle was empty, oversized, or malformed."]
    #[error("invalid LND gRPC certificate authority")]
    InvalidCertificateAuthority,
    #[doc = " The strict verifier for the explicit CA bundle could not be built."]
    #[error("LND gRPC TLS client setup failed")]
    ClientSetup,
    #[doc = " The TLS transport to the gRPC origin could not be established."]
    #[error("LND gRPC channel setup failed")]
    ChannelSetup,
    #[doc = " The RPC call failed without a deadline or size verdict."]
    #[error("LND gRPC transport failed")]
    Transport,
    #[doc = " The configured call deadline elapsed."]
    #[error("LND gRPC request timed out")]
    Timeout,
    #[doc = " The response exceeded the configured byte limit."]
    #[error("LND gRPC response exceeded its byte limit")]
    ResponseTooLarge,
    #[doc = " The response was not a single uncompressed unary protobuf frame."]
    #[error("LND gRPC response was not a single uncompressed protobuf frame")]
    MalformedResponse,
}

#[doc = " Bounded protobuf evidence for one successful call."]
#[derive(Clone, PartialEq, Eq)]
pub struct GrpcResponse {
    #[doc = " Closed request that produced this response."]
    pub request: Request,
    #[doc = " Exact protobuf wire bytes of the response message, copied unchanged"]
    #[doc = " from the single uncompressed unary gRPC frame."]
    #[doc = ""]
    #[doc = " This is not a re-encoding of the decoded typed message: fields unknown"]
    #[doc = " to the local `lnrpc` schema are preserved byte-for-byte."]
    pub body: Vec<u8>,
}

#[doc = " Authenticated response bytes together with the peer established by Noise."]
#[doc = ""]
#[doc = " The key identifies transport authority for the current LNC pairing. It is"]
#[doc = " not the LND node identity returned by `GetInfo`."]
#[derive(Clone, PartialEq, Eq)]
pub struct LncGrpcResponse {
    #[doc = " Exact protobuf message bytes returned by the unary RPC."]
    pub response: GrpcResponse,
    #[doc = " Compressed secp256k1 peer authenticated by the Noise handshake."]
    pub peer: PublicKey,
}

#[doc = " Peer authority expected for one LNC request."]
#[non_exhaustive]
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum LncPeerExpectation {
    #[doc = " Permit an unpinned `GetInfo` bootstrap and learn its authenticated peer."]
    BootstrapGetInfo,
    #[doc = " Require the peer already retained by an accepted `GetInfo`."]
    Pinned(PublicKey),
}

impl fmt::Debug for LncPeerExpectation {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::BootstrapGetInfo => f.write_str("BootstrapGetInfo"),
            Self::Pinned(_) => f.write_str("Pinned([redacted])"),
        }
    }
}

impl fmt::Debug for LncGrpcResponse {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("LncGrpcResponse")
            .field("response", &self.response)
            .field("peer", &"[redacted]")
            .finish()
    }
}

impl fmt::Debug for GrpcResponse {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("GrpcResponse")
            .field("request", &self.request)
            .field("body_bytes", &self.body.len())
            .finish_non_exhaustive()
    }
}
