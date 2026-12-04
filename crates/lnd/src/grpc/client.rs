#![doc = " Reusable bounded async client for one gRPC origin and validated read-only"]
#![doc = " credential."]

use std::{
    fmt,
    net::SocketAddr,
    sync::{Arc, Mutex},
    time::Instant,
};

use tokio::time::error::Elapsed;
use tonic::transport::Channel;

use clams_source::lnd_rest::Request;
use rustls::client::danger::ServerCertVerifier;

use super::types::{GrpcEndpoint, GrpcError, GrpcLimits, GrpcMacaroon, GrpcResponse};

use super::failure::Failure;

mod access;
pub use access::GrpcAccess;

#[doc = " Closed trust mode for one client."]
enum GrpcTrust {
    #[doc = " Strict bundled Web PKI roots through tonic's HTTPS connector."]
    WebPki,
    #[doc = " Strict roots plus the operator bundle and its narrow LND leaf pin."]
    Pinned(Arc<dyn ServerCertVerifier>),
}

impl fmt::Debug for GrpcTrust {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::WebPki => f.write_str("WebPki"),
            Self::Pinned(_) => f.write_str("Pinned"),
        }
    }
}

#[doc = " Reusable async client for one gRPC origin and validated read-only"]
#[doc = " credential."]
#[doc = ""]
#[doc = " The first successful fetch keeps its connected channel, and later fetches"]
#[doc = " multiplex over that one HTTP/2 connection. Any failed fetch drops it, so"]
#[doc = " the next fetch opens a fresh channel. The kept channel's connection is"]
#[doc = " driven by the async runtime that opened it, so drive every fetch of one"]
#[doc = " client on one runtime."]
pub struct GrpcClient {
    address: String,
    trust: GrpcTrust,
    macaroon: GrpcMacaroon,
    limits: GrpcLimits,
    proxy: Option<clams_source::proxy::TorProxy>,
    authority: Arc<()>,
    channel: Mutex<Option<Channel>>,
}

#[doc = " Opaque direct-gRPC request prepared for one client and one absolute deadline."]
#[doc = ""]
#[doc = " The bounded resolver result and closed request are retained privately. The"]
#[doc = " request can only be fetched by the client that prepared it, and preparation"]
#[doc = " time, DNS resolution, channel setup, and RPC all share the same deadline."]
pub struct PreparedGrpcRequest {
    authority: Arc<()>,
    request: Request,
    deadline: Instant,
    addresses: Vec<SocketAddr>,
}

impl fmt::Debug for PreparedGrpcRequest {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("PreparedGrpcRequest")
            .field("request", &"[closed request]")
            .field("addresses", &self.addresses.len())
            .finish_non_exhaustive()
    }
}

impl fmt::Debug for GrpcClient {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("GrpcClient")
            .field("trust", &self.trust)
            .field("limits", &self.limits)
            .field("macaroon", &self.macaroon)
            .finish_non_exhaustive()
    }
}

impl GrpcClient {
    #[doc = " Initialize a closed client for one explicit origin and validated"]
    #[doc = " macaroon without contacting the node."]
    #[doc = ""]
    #[doc = " `Trust::AdditionalPem` builds the strict verifier once, here: the"]
    #[doc = " bundled Web PKI roots extended with the operator's PEM bundle, with"]
    #[doc = " the narrow LND `CA:TRUE` leaf-pin exception from `crate::tls`."]
    #[doc = " `Trust::WebPki` uses tonic's explicit bundled Web PKI roots."]
    #[doc = " TLS verification is never weakened."]
    #[doc = ""]
    #[doc = " # Errors"]
    #[doc = " Returns a redacted CA, client-setup failure."]
    pub fn new(
        endpoint: &GrpcEndpoint,
        macaroon: GrpcMacaroon,
        limits: GrpcLimits,
        trust: crate::Trust<'_>,
    ) -> Result<Self, GrpcError> {
        Ok(Self::from_access(GrpcAccess::new(
            endpoint, macaroon, limits, trust,
        )?))
    }

    #[doc = " Consume locally validated material into the existing lazy gRPC client."]
    #[doc = ""]
    #[doc = " This assembles client state without resolving or contacting the endpoint."]
    #[must_use]
    pub fn from_access(access: GrpcAccess) -> Self {
        access.inner.into_client()
    }

    #[doc = " Routes onion requests through an explicit `SOCKS5h` proxy; clearnet requests connect directly."]
    #[must_use]
    pub fn with_proxy(mut self, proxy: Option<&clams_source::proxy::TorProxy>) -> Self {
        self.proxy = proxy.cloned();
        self.replace_channel(None);
        self
    }

    #[doc = " Resolve and bind one closed read-only request to this client and its"]
    #[doc = " single absolute deadline."]
    #[doc = ""]
    #[doc = " DNS runs through the process-owned bounded resolver before a runtime is"]
    #[doc = " entered. The returned addresses are limited by `clams-dns`; no further"]
    #[doc = " lookup is performed by the channel connector. DNS, channel setup, and"]
    #[doc = " the eventual RPC share one monotonic deadline."]
    #[doc = ""]
    #[doc = " # Errors"]
    #[doc = " Returns a redacted profile, DNS, endpoint, or timeout failure."]
    pub fn prepare_fetch(&self, request: &Request) -> Result<PreparedGrpcRequest, GrpcError> {
        self.prepare_fetch_with_deadline(request, None)
    }

    #[doc = r" Prepare one request before both the configured deadline and `deadline`."]
    #[doc = r""]
    #[doc = r" The resulting opaque value carries the effective instant through DNS,"]
    #[doc = r" channel setup, and the eventual RPC."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" Returns the same redacted failures as [`Self::prepare_fetch`]."]
    pub fn prepare_fetch_until(
        &self,
        request: &Request,
        deadline: Instant,
    ) -> Result<PreparedGrpcRequest, GrpcError> {
        self.prepare_fetch_with_deadline(request, Some(deadline))
    }

    fn prepare_fetch_with_deadline(
        &self,
        request: &Request,
        requested: Option<Instant>,
    ) -> Result<PreparedGrpcRequest, GrpcError> {
        let configured = Instant::now()
            .checked_add(self.limits.deadline())
            .ok_or(GrpcError::InvalidLimits)?;
        let deadline = requested.map_or(configured, |deadline| deadline.min(configured));
        self.prepare_fetch_at(request, deadline)
    }

    fn prepare_fetch_at(
        &self,
        request: &Request,
        deadline: Instant,
    ) -> Result<PreparedGrpcRequest, GrpcError> {
        if Instant::now() >= deadline {
            return Err(GrpcError::Timeout);
        }
        let target = parse_target(&self.address)?;
        let addresses = if self.kept_channel().is_some() {
            if target.onion && self.proxy.is_none() {
                return Err(GrpcError::TorProxyRequired);
            }
            Vec::new()
        } else {
            self.resolve_target_addresses(&target, deadline)?
        };
        if Instant::now() >= deadline {
            return Err(GrpcError::Timeout);
        }
        Ok(PreparedGrpcRequest {
            authority: Arc::clone(&self.authority),
            request: *request,
            deadline,
            addresses,
        })
    }

    fn resolve_target_addresses(
        &self,
        target: &Target,
        deadline: Instant,
    ) -> Result<Vec<SocketAddr>, GrpcError> {
        if target.onion {
            let proxy = self.proxy.as_ref().ok_or(GrpcError::TorProxyRequired)?;
            return clams_dns::resolve_all(&proxy.host(), proxy.port(), deadline)
                .map_err(map_dns_error);
        }
        if !target.tls {
            return Err(GrpcError::InvalidEndpoint);
        }
        clams_dns::resolve_all(&target.host, target.port, deadline).map_err(map_dns_error)
    }

    #[doc = " Fetch one prepared closed request over direct gRPC without retry."]
    #[doc = ""]
    #[doc = " The request reuses the client's kept channel when one exists and"]
    #[doc = " otherwise opens one; a failure drops the kept channel. The macaroon is attached as gRPC metadata on the call. The absolute"]
    #[doc = " deadline prepared before DNS covers channel setup and the RPC; a late"]
    #[doc = " successful response is still a timeout. The configured byte bound is"]
    #[doc = " checked on the frame's declared length before allocation and through"]
    #[doc = " `max_decoding_message_size` on the decoded message."]
    #[doc = ""]
    #[doc = " # Errors"]
    #[doc = " Returns a redacted client, profile, setup, transport, timeout, or size"]
    #[doc = " failure."]
    pub async fn fetch(&self, prepared: PreparedGrpcRequest) -> Result<GrpcResponse, GrpcError> {
        if !Arc::ptr_eq(&self.authority, &prepared.authority) {
            return Err(GrpcError::PreparedGrpcRequestMismatch);
        }
        let deadline = tokio::time::Instant::from_std(prepared.deadline);
        if tokio::time::Instant::now() >= deadline {
            return Err(GrpcError::Timeout);
        }
        let result = match tokio::time::timeout_at(deadline, self.perform(&prepared)).await {
            Err(Elapsed { .. }) => Err(GrpcError::Timeout),
            Ok(Err(GrpcError::Transport | GrpcError::ChannelSetup))
                if tokio::time::Instant::now() >= deadline =>
            {
                Err(GrpcError::Timeout)
            }
            Ok(Ok(_response)) if tokio::time::Instant::now() >= deadline => Err(GrpcError::Timeout),
            Ok(result) => result,
        };
        if result.is_err() {
            self.replace_channel(None);
        }
        result
    }

    async fn perform(&self, prepared: &PreparedGrpcRequest) -> Result<GrpcResponse, GrpcError> {
        let remaining = prepared.deadline.saturating_duration_since(Instant::now());
        if remaining.is_zero() {
            return Err(GrpcError::Timeout);
        }
        let channel = match self.kept_channel() {
            Some(channel) => channel,
            None => self.connect(prepared, remaining).await?,
        };
        let response = super::rpc::perform(
            channel.clone(),
            &prepared.request,
            &self.macaroon,
            self.limits,
            None,
        )
        .await?;
        self.replace_channel(Some(channel));
        Ok(response)
    }

    async fn connect(
        &self,
        prepared: &PreparedGrpcRequest,
        remaining: std::time::Duration,
    ) -> Result<Channel, GrpcError> {
        let target = parse_target(&self.address)?;
        let addresses = if prepared.addresses.is_empty() {
            self.resolve_target_addresses(&target, prepared.deadline)?
        } else {
            prepared.addresses.clone()
        };
        let tls_mode = match &self.trust {
            GrpcTrust::WebPki => super::connector::TlsMode::WebPki,
            GrpcTrust::Pinned(verifier) => super::connector::TlsMode::Pinned(Arc::clone(verifier)),
        };
        if target.onion {
            if self.proxy.is_none() {
                return Err(GrpcError::TorProxyRequired);
            }
            let tls = if target.tls {
                tls_mode
            } else {
                super::connector::TlsMode::Plaintext
            };
            return Ok(super::connector::connect_via_socks5(
                &self.address,
                &target.host,
                target.port,
                addresses,
                remaining,
                tls,
            )
            .await?);
        }
        if !target.tls {
            return Err(GrpcError::InvalidEndpoint);
        }
        Ok(
            super::connector::connect(&self.address, &target.host, addresses, remaining, tls_mode)
                .await?,
        )
    }

    #[doc = " A clone of the kept channel; a poisoned slot keeps nothing."]
    fn kept_channel(&self) -> Option<Channel> {
        match self.channel.lock() {
            Ok(slot) => slot.clone(),
            Err(poisoned) => {
                drop(poisoned);
                None
            }
        }
    }

    #[doc = " Keep `channel`, or drop the kept one when `None`; a poisoned slot keeps nothing."]
    fn replace_channel(&self, channel: Option<Channel>) {
        match self.channel.lock() {
            Ok(mut slot) => *slot = channel,
            Err(poisoned) => drop(poisoned),
        }
    }
}

struct Target {
    host: String,
    port: u16,
    tls: bool,
    onion: bool,
}

fn parse_target(address: &str) -> Result<Target, GrpcError> {
    let uri: tonic::codegen::http::Uri = address.parse().map_err(Failure::Uri)?;
    let tls = match uri.scheme_str() {
        Some("https") => true,
        Some("http") => false,
        _ => return Err(GrpcError::InvalidEndpoint),
    };
    let authority = uri.authority().ok_or(GrpcError::InvalidEndpoint)?;
    let host = authority.host().to_owned();
    let port = authority
        .port_u16()
        .filter(|port| *port != 0)
        .ok_or(GrpcError::InvalidEndpoint)?;
    let onion = crate::is_onion_host(&host);
    Ok(Target {
        host,
        port,
        tls,
        onion,
    })
}

const fn map_dns_error(error: clams_dns::Error) -> GrpcError {
    match error {
        clams_dns::Error::OnionAddressBlocked => GrpcError::TorProxyRequired,
        clams_dns::Error::Expired => GrpcError::Timeout,
        clams_dns::Error::InvalidInput
        | clams_dns::Error::Busy
        | clams_dns::Error::TooManyAddresses
        | clams_dns::Error::Startup
        | clams_dns::Error::Lookup
        | clams_dns::Error::Unavailable
        | _ => GrpcError::ChannelSetup,
    }
}

