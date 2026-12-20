#![doc = " Client-bound request admission and scoped LNC session execution."]

use std::{net::SocketAddr, sync::Arc, time::Instant};

use clams_source::lnd_rest::Request;
use lnd_rs::transport::{Transport, mailbox::MailboxTransport};
use tokio::time::error::Elapsed;
use tonic::codegen::http::Uri;

use super::super::types::{GrpcError, GrpcLimits, LncGrpcResponse, LncPeerExpectation};
use super::{LncGrpcClient, PreparedLncRequest, authenticated_peer, handshake_macaroon};

impl LncGrpcClient {
    #[doc = r" Fetch one prepared request without retry or authority fallback."]
    #[doc = r""]
    #[doc = r" The initial dial tries each resolved mailbox address once. The connection"]
    #[doc = r" that accepts the socket validates the actual Noise-handshake macaroon before"]
    #[doc = r" creating an RPC service. No file-supplied macaroon is used to mask or"]
    #[doc = r" replace the handshake authority. A failed exchange closes and discards the"]
    #[doc = r" mailbox session; a later caller step may explicitly retry."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" Rejects malformed handshake authority, timeout, framing, resource, and"]
    #[doc = r" transport failures without retaining secret values."]
    pub async fn fetch(
        &mut self,
        prepared: PreparedLncRequest,
    ) -> Result<LncGrpcResponse, GrpcError> {
        if let Err(error) = self.admit_prepared(&prepared) {
            self.poison();
            return Err(error);
        }
        let PreparedLncRequest {
            request,
            deadline: std_deadline,
            resolved_addresses,
            authority: _,
            expectation,
        } = prepared;
        let deadline = tokio::time::Instant::from_std(std_deadline);
        let result = match tokio::time::timeout_at(
            deadline,
            self.fetch_inner(&request, expectation, &resolved_addresses, std_deadline),
        )
        .await
        {
            Err(Elapsed { .. }) => Err(GrpcError::Timeout),
            Ok(Err(GrpcError::ChannelSetup | GrpcError::Transport))
                if Instant::now() >= std_deadline =>
            {
                Err(GrpcError::Timeout)
            }
            Ok(Ok(_response)) if Instant::now() >= std_deadline => Err(GrpcError::Timeout),
            Ok(result) => result,
        };
        if result.is_err() {
            self.poison();
        }
        if let Ok(response) = &result {
            self.authenticated_peer = Some(response.peer);
        }
        result
    }

    fn admit_prepared(&self, prepared: &PreparedLncRequest) -> Result<(), GrpcError> {
        if !Arc::ptr_eq(&self.authority, &prepared.authority) {
            return Err(GrpcError::PreparedRequestMismatch);
        }
        if matches!(prepared.expectation, LncPeerExpectation::BootstrapGetInfo)
            && (prepared.request != Request::GetInfo || self.authenticated_peer.is_some())
        {
            return Err(GrpcError::InvalidPeerExpectation);
        }
        if let (LncPeerExpectation::Pinned(expected), Some(authenticated)) =
            (prepared.expectation, self.authenticated_peer)
            && expected != authenticated
        {
            return Err(GrpcError::AuthenticatedPeerMismatch);
        }
        Ok(())
    }

    async fn fetch_inner(
        &mut self,
        request: &Request,
        expectation: LncPeerExpectation,
        resolved_addresses: &[SocketAddr],
        deadline: Instant,
    ) -> Result<LncGrpcResponse, GrpcError> {
        let was_connected = self.connected;
        self.connected = false;
        let mut transport = if was_connected {
            self.transport.take().ok_or(GrpcError::ChannelSetup)?
        } else {
            self.connect_mailbox(resolved_addresses).await?
        };
        let result = async {
            perform_authenticated_request(
                &mut transport,
                &self.endpoint,
                self.limits,
                request,
                expectation,
            )
            .await
        }
        .await;
        match result {
            Ok(response) => {
                self.transport = Some(transport);
                self.connected = true;
                Ok(response)
            }
            Err(error) => {
                drop(
                    tokio::time::timeout_at(
                        tokio::time::Instant::from_std(deadline),
                        transport.disconnect(),
                    )
                    .await,
                );
                self.connected = false;
                Err(error)
            }
        }
    }

    async fn connect_mailbox(
        &self,
        addresses: &[SocketAddr],
    ) -> Result<MailboxTransport, GrpcError> {
        let mut last = GrpcError::ChannelSetup;
        for address in addresses {
            let transport =
                MailboxTransport::new(Some(self.endpoint.clone())).with_resolved_address(*address);
            let mut transport = match &self.tls_config {
                Some(config) => transport.with_tls_config(Arc::clone(config)),
                None => transport,
            };
            match transport
                .connect(
                    &self.credentials.server_host,
                    &self.credentials.pairing_phrase,
                    &self.credentials.local_key,
                    &self.credentials.remote_key,
                )
                .await
                .or(Err(GrpcError::ChannelSetup))
            {
                Ok(()) => return Ok(transport),
                Err(error) => last = error,
            }
        }
        Err(last)
    }
}

async fn perform_authenticated_request(
    transport: &mut MailboxTransport,
    endpoint: &str,
    limits: GrpcLimits,
    request: &Request,
    expectation: LncPeerExpectation,
) -> Result<LncGrpcResponse, GrpcError> {
    let request_macaroon = handshake_macaroon(&transport.metadata())?;
    let peer = authenticated_peer(transport)?;
    if let LncPeerExpectation::Pinned(expected) = expectation
        && peer != expected
    {
        return Err(GrpcError::AuthenticatedPeerMismatch);
    }
    let service = transport.service().await.or(Err(GrpcError::ChannelSetup))?;
    let origin: Uri = format!("http://{endpoint}")
        .parse()
        .or(Err(GrpcError::InvalidEndpoint))?;
    super::super::rpc::perform(service, request, &request_macaroon, limits, Some(origin))
        .await
        .map(|response| LncGrpcResponse { response, peer })
}
