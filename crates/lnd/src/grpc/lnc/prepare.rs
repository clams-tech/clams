#![doc = r" LNC gRPC fetch preparation: endpoint resolution under a deadline."]
use std::{net::SocketAddr, sync::Arc, time::Instant};

use clams_source::lnd_rest::Request;
use tonic::codegen::http::Uri;

use super::super::failure::Failure;
use super::super::types::{GrpcError, LncPeerExpectation};
use super::{LncGrpcClient, PreparedLncRequest};

impl LncGrpcClient {
    #[doc = r" Resolves every mailbox address outside the async runtime and starts one"]
    #[doc = r" monotonic deadline for DNS, connect, handshake and RPC."]
    #[doc = r""]
    #[doc = r" The returned opaque request must be passed to [`Self::fetch`]. When a"]
    #[doc = r" mailbox session is already connected, no new address lookup is needed."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" Rejects profile mismatch, endpoint lookup, or deadline failures before"]
    #[doc = r" entering the async runtime."]
    pub fn prepare_fetch(
        &self,
        request: &Request,
        expectation: LncPeerExpectation,
    ) -> Result<PreparedLncRequest, GrpcError> {
        self.prepare_fetch_with_deadline(request, expectation, None)
    }

    #[doc = r" Prepare one request before both the configured deadline and `deadline`."]
    #[doc = r""]
    #[doc = r" The opaque result binds the effective instant to this client authority"]
    #[doc = r" and peer expectation."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" Returns the same redacted failures as [`Self::prepare_fetch`]."]
    pub fn prepare_fetch_until(
        &self,
        request: &Request,
        expectation: LncPeerExpectation,
        deadline: Instant,
    ) -> Result<PreparedLncRequest, GrpcError> {
        self.prepare_fetch_with_deadline(request, expectation, Some(deadline))
    }

    fn prepare_fetch_with_deadline(
        &self,
        request: &Request,
        expectation: LncPeerExpectation,
        requested: Option<Instant>,
    ) -> Result<PreparedLncRequest, GrpcError> {
        if matches!(expectation, LncPeerExpectation::BootstrapGetInfo)
            && (request != &Request::GetInfo || self.authenticated_peer.is_some())
        {
            return Err(GrpcError::InvalidPeerExpectation);
        }
        let configured = Instant::now()
            .checked_add(self.limits.deadline())
            .ok_or(GrpcError::Timeout)?;
        let deadline = requested.map_or(configured, |deadline| deadline.min(configured));
        if Instant::now() >= deadline {
            return Err(GrpcError::Timeout);
        }
        self.prepare_fetch_at(request, expectation, deadline)
    }

    fn prepare_fetch_at(
        &self,
        request: &Request,
        expectation: LncPeerExpectation,
        deadline: Instant,
    ) -> Result<PreparedLncRequest, GrpcError> {
        let resolved_addresses = if self.connected {
            Vec::new()
        } else {
            resolve_endpoint(&self.endpoint, deadline)?
        };
        if Instant::now() >= deadline {
            return Err(GrpcError::Timeout);
        }
        Ok(PreparedLncRequest {
            request: *request,
            deadline,
            resolved_addresses,
            authority: Arc::clone(&self.authority),
            expectation,
        })
    }
}

fn resolve_endpoint(endpoint: &str, deadline: Instant) -> Result<Vec<SocketAddr>, GrpcError> {
    let uri: Uri = format!("http://{endpoint}").parse().map_err(Failure::Uri)?;
    let host = uri.host().ok_or(GrpcError::InvalidEndpoint)?;
    let host = host
        .strip_prefix('[')
        .and_then(|host| host.strip_suffix(']'))
        .unwrap_or(host);
    let port = uri.port_u16().ok_or(GrpcError::InvalidEndpoint)?;
    if crate::is_onion_host(host) {
        return Err(GrpcError::TorProxyRequired);
    }
    clams_dns::resolve_all(host, port, deadline).map_err(|error| match error {
        clams_dns::Error::OnionAddressBlocked => GrpcError::TorProxyRequired,
        clams_dns::Error::Expired => GrpcError::Timeout,
        clams_dns::Error::InvalidInput
        | clams_dns::Error::Busy
        | clams_dns::Error::TooManyAddresses
        | clams_dns::Error::Startup
        | clams_dns::Error::Lookup
        | clams_dns::Error::Unavailable
        | _ => GrpcError::ChannelSetup,
    })
}
