#![doc = "LND client access: transport selection and prepared client for a connection."]

use super::{LndConnectionError, LndSyncClient, MAX_LND_TLS_PEM_BYTES};
use crate::cause::because;
use clams_storage_sqlite::api::catalogue::{LndConnectionConfiguration, LndTransport};

enum LndTransportAccess {
    Rest(clams_lnd::RestAccess),
    Grpc(clams_lnd::grpc::GrpcAccess),
}

pub(super) struct LndClientAccess {
    transport: LndTransportAccess,
}

impl LndClientAccess {
    pub(super) fn prepare(
        settings: &LndConnectionConfiguration,
        macaroon: &[u8],
        ca_pem: Option<&[u8]>,
    ) -> Result<Self, LndConnectionError> {
        let transport_trust = runtime_tls_trust(ca_pem)?;
        let transport = match settings.transport {
            LndTransport::Rest => {
                let credential = clams_lnd::LndMacaroonCredential::parse_for_profile(
                    macaroon,
                    read_profile(settings),
                )
                .map_err(because(LndConnectionError::InvalidMacaroon))?;
                let endpoint = clams_lnd::Endpoint::parse(&settings.endpoint)
                    .map_err(because(LndConnectionError::InvalidConfiguration))?;
                let limits =
                    clams_lnd::Limits::new(super::REQUEST_TIMEOUT, super::MAX_RESPONSE_BYTES)
                        .map_err(because(LndConnectionError::InvalidConfiguration))?;
                let access =
                    clams_lnd::RestAccess::new(endpoint, credential, limits, transport_trust)
                        .map_err(because(LndConnectionError::InvalidTransportConfiguration))?;
                LndTransportAccess::Rest(access)
            }
            LndTransport::Grpc => {
                let grpc_macaroon = clams_lnd::grpc::GrpcMacaroon::parse_for_profile(
                    macaroon,
                    read_profile(settings),
                )
                .map_err(because(LndConnectionError::InvalidMacaroon))?;
                let endpoint = clams_lnd::grpc::GrpcEndpoint::parse(&settings.endpoint)
                    .map_err(because(LndConnectionError::InvalidConfiguration))?;
                let limits = clams_lnd::grpc::GrpcLimits::new(
                    super::REQUEST_TIMEOUT,
                    super::MAX_RESPONSE_BYTES,
                )
                .map_err(because(LndConnectionError::InvalidConfiguration))?;
                let access = clams_lnd::grpc::GrpcAccess::new(
                    &endpoint,
                    grpc_macaroon,
                    limits,
                    transport_trust,
                )
                .map_err(because(LndConnectionError::InvalidTransportConfiguration))?;
                LndTransportAccess::Grpc(access)
            }
            LndTransport::Lnc => {
                return Err(LndConnectionError::InvalidTransportConfiguration);
            }
        };
        Ok(Self { transport })
    }

    pub(super) fn into_client(self) -> Result<LndSyncClient, LndConnectionError> {
        match self.transport {
            LndTransportAccess::Rest(access) => {
                Ok(LndSyncClient::Rest(clams_lnd::Client::from_access(access)))
            }
            LndTransportAccess::Grpc(access) => {
                let client = clams_lnd::grpc::GrpcClient::from_access(access);
                Ok(LndSyncClient::Grpc {
                    client,
                    runtime: sync_runtime()?,
                })
            }
        }
    }
}

pub(super) struct LncClientAccess {
    access: clams_lnd::grpc::LncAccess,
}

impl LncClientAccess {
    pub(super) fn prepare(
        settings: &LndConnectionConfiguration,
        credentials: clams_lnd::grpc::LncPairingCredentials,
        ca_pem: Option<&[u8]>,
    ) -> Result<Self, LndConnectionError> {
        if settings.transport != LndTransport::Lnc {
            return Err(LndConnectionError::InvalidTransportConfiguration);
        }
        let limits =
            clams_lnd::grpc::GrpcLimits::new(super::LNC_REQUEST_TIMEOUT, super::MAX_RESPONSE_BYTES)
                .map_err(because(LndConnectionError::InvalidConfiguration))?;
        let transport_trust = runtime_tls_trust(ca_pem)?;
        let access = clams_lnd::grpc::LncAccess::new(
            &settings.endpoint,
            credentials,
            settings.profile.includes_native(),
            limits,
            transport_trust,
        )
        .map_err(because(LndConnectionError::InvalidTransportConfiguration))?;
        Ok(Self { access })
    }

    pub(super) fn into_client(self) -> Result<LndSyncClient, LndConnectionError> {
        let client = clams_lnd::grpc::LncGrpcClient::from_access(self.access);
        Ok(LndSyncClient::Lnc {
            client: Box::new(client),
            runtime: sync_runtime()?,
        })
    }
}

fn runtime_tls_trust(ca_pem: Option<&[u8]>) -> Result<clams_lnd::Trust<'_>, LndConnectionError> {
    match ca_pem {
        Some(bytes) if !bytes.is_empty() && bytes.len() <= MAX_LND_TLS_PEM_BYTES => {
            Ok(clams_lnd::Trust::AdditionalPem(bytes))
        }
        Some(_) => Err(LndConnectionError::InvalidTransportConfiguration),
        None => Ok(clams_lnd::Trust::WebPki),
    }
}

#[doc = r" Builds the session's bounded current-thread runtime without any I/O."]
#[doc = r""]
#[doc = r" Each gRPC fetch is bounded by the configured transport deadline, so the"]
#[doc = r" synchronous `step` never blocks beyond it."]
fn sync_runtime() -> Result<tokio::runtime::Runtime, LndConnectionError> {
    super::client::ensure_sync_context()?;
    tokio::runtime::Builder::new_current_thread()
        .enable_io()
        .enable_time()
        .build()
        .map_err(because(LndConnectionError::InvalidTransportConfiguration))
}

const fn read_profile(settings: &LndConnectionConfiguration) -> clams_lnd::LndReadProfile {
    if settings.profile.includes_native() {
        clams_lnd::LndReadProfile::SettlementAndNative
    } else {
        clams_lnd::LndReadProfile::SettlementHistory
    }
}
