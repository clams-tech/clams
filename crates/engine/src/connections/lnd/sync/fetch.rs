#![doc = "Fetches LND pages over REST or gRPC and classifies failures."]

use super::super::{LndConnectionError, LndSyncClient, LndSyncSession};
use crate::cause::Caused as _;
use crate::connections::SyncExecution;
use clams_lnd::grpc::{GrpcError, LncPeerExpectation};
use clams_source::lnd_rest::Request;
use std::time::Instant;

pub(super) enum Fetched {
    Body(Vec<u8>),
    TooLarge,
    Failed,
}

fn failed_rest(error: clams_lnd::Error) -> Fetched {
    if matches!(error, clams_lnd::Error::ResponseTooLarge) {
        Fetched::TooLarge
    } else {
        Fetched::Failed
    }
}

fn grpc_failure(error: GrpcError) -> Result<Fetched, LndConnectionError> {
    match error {
        authority @ GrpcError::MacaroonAuthority(_) => Err(LndConnectionError::InvalidMacaroon
            .with_cause(crate::cause::CauseSource::new(authority))),
        GrpcError::InvalidMacaroon | GrpcError::InvalidLncCredentials => {
            Err(LndConnectionError::InvalidMacaroon)
        }
        GrpcError::PreparedRequestMismatch
        | GrpcError::InvalidPeerExpectation
        | GrpcError::AuthenticatedPeerMismatch
        | GrpcError::MissingAuthenticatedPeer => Err(LndConnectionError::LncTransportAuthority),
        GrpcError::ResponseTooLarge => Ok(Fetched::TooLarge),
        GrpcError::InvalidEndpoint
        | GrpcError::PreparedGrpcRequestMismatch
        | GrpcError::InvalidLimits
        | GrpcError::InvalidCertificateAuthority
        | GrpcError::ClientSetup
        | GrpcError::ChannelSetup
        | GrpcError::Transport
        | GrpcError::Timeout
        | GrpcError::MalformedResponse
        | _ => Ok(Fetched::Failed),
    }
}

impl LndSyncSession {
    pub(super) fn fetch(
        &mut self,
        execution: &SyncExecution<'_>,
        request: &Request,
    ) -> Result<Fetched, LndConnectionError> {
        if matches!(
            &self.client,
            LndSyncClient::Grpc { .. } | LndSyncClient::Lnc { .. }
        ) {
            super::super::config::ensure_sync_context()?;
        }
        execution.admit(Instant::now())?;
        let deadline = execution.deadline();
        let Self {
            client, progress, ..
        } = self;
        match client {
            LndSyncClient::Rest(client) => match client.fetch_until(request, deadline) {
                Ok(response) if (200..=299).contains(&response.status) => {
                    Ok(Fetched::Body(response.body))
                }
                Ok(_) => Ok(Fetched::Failed),
                Err(error) => Ok(failed_rest(error)),
            },
            LndSyncClient::Grpc { client, runtime } => client
                .prepare_fetch_until(request, deadline)
                .and_then(|prepared| runtime.block_on(client.fetch(prepared)))
                .map_or_else(grpc_failure, |response| Ok(Fetched::Body(response.body))),
            LndSyncClient::Lnc { client, runtime } => {
                let expectation = progress.peer.map_or(
                    LncPeerExpectation::BootstrapGetInfo,
                    LncPeerExpectation::Pinned,
                );
                client
                    .prepare_fetch_until(request, expectation, deadline)
                    .and_then(|prepared| runtime.block_on(client.fetch(prepared)))
                    .map_or_else(grpc_failure, |response| {
                        progress.peer = Some(response.peer);
                        Ok(Fetched::Body(response.response.body))
                    })
            }
        }
    }
}
