#![doc = "Core Lightning client access: transport selection and prepared client for a connection."]

use super::{CoreLnConnectionError, MAX_CORE_LN_CA_BYTES, types::CoreLnTransportClient};
use crate::cause::because;
use clams_storage_sqlite::api::catalogue::{CoreLnConnectionConfiguration, CoreLnTransport};

enum CoreLnTransportAccess {
    Rest(clams_cln::RestAccess),
    Commando(clams_cln::CommandoAccess),
}

pub(super) struct CoreLnClientAccess {
    transport: CoreLnTransportAccess,
}

impl CoreLnClientAccess {
    pub(super) fn prepare(
        settings: &CoreLnConnectionConfiguration,
        rune: &str,
        ca_pem: Option<&[u8]>,
    ) -> Result<Self, CoreLnConnectionError> {
        let profile = match settings.sync_profile {
            clams_storage_sqlite::api::catalogue::CoreLnSyncProfile::NativeHistory => {
                clams_cln::ClnReadProfile::NativeHistory
            }
            clams_storage_sqlite::api::catalogue::CoreLnSyncProfile::SettlementHistory => {
                clams_cln::ClnReadProfile::SettlementHistory
            }
            clams_storage_sqlite::api::catalogue::CoreLnSyncProfile::SettlementAndNativeMovements => {
                clams_cln::ClnReadProfile::SettlementAndNativeMovements
            }
            clams_storage_sqlite::api::catalogue::CoreLnSyncProfile::SettlementAndNativeMovementsAndPeerChannels => {
                clams_cln::ClnReadProfile::SettlementAndNativeMovementsAndPeerChannels
            }
        };
        let credential = clams_cln::ClnRuneCredential::parse_for_profile(rune, profile)
            .map_err(because(CoreLnConnectionError::InvalidRune))?;
        let limits = clams_cln::Limits::new(super::REQUEST_TIMEOUT, super::MAX_RESPONSE_BYTES)
            .map_err(because(CoreLnConnectionError::InvalidConfiguration))?;
        let transport = match settings.transport {
            CoreLnTransport::Rest => {
                let transport_trust = match ca_pem {
                    Some(bytes) if !bytes.is_empty() && bytes.len() <= MAX_CORE_LN_CA_BYTES => {
                        clams_cln::Trust::AdditionalPem(bytes)
                    }
                    Some(_) => return Err(CoreLnConnectionError::InvalidTransportConfiguration),
                    None => clams_cln::Trust::WebPki,
                };
                let endpoint = clams_cln::Endpoint::parse(&settings.endpoint)
                    .map_err(because(CoreLnConnectionError::InvalidConfiguration))?;
                let access =
                    clams_cln::RestAccess::new(endpoint, credential, limits, transport_trust)
                        .map_err(because(
                            CoreLnConnectionError::InvalidTransportConfiguration,
                        ))?;
                CoreLnTransportAccess::Rest(access)
            }
            CoreLnTransport::Commando => {
                if ca_pem.is_some() {
                    return Err(CoreLnConnectionError::InvalidTransportConfiguration);
                }
                let endpoint = clams_cln::CommandoEndpoint::parse(&settings.endpoint)
                    .map_err(because(CoreLnConnectionError::InvalidConfiguration))?;
                let access =
                    clams_cln::CommandoAccess::new(endpoint, settings.node_id, credential, limits)
                        .map_err(because(
                            CoreLnConnectionError::InvalidTransportConfiguration,
                        ))?;
                CoreLnTransportAccess::Commando(access)
            }
        };
        Ok(Self { transport })
    }

    pub(super) fn into_client(
        self,
        proxy: Option<&clams_source::proxy::TorProxy>,
    ) -> Result<CoreLnTransportClient, CoreLnConnectionError> {
        match self.transport {
            CoreLnTransportAccess::Rest(access) => Ok(CoreLnTransportClient::Rest(Box::new(
                clams_cln::Client::from_access(access),
            ))),
            CoreLnTransportAccess::Commando(access) => {
                let client = clams_cln::CommandoClient::from_access(access, proxy).map_err(
                    because(CoreLnConnectionError::InvalidTransportConfiguration),
                )?;
                Ok(CoreLnTransportClient::Commando(Box::new(client)))
            }
        }
    }
}
