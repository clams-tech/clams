#![doc = "NWC connection settings validation and source owner."]

use super::NwcConnectionError;
use crate::EngineRead;
use crate::cause::because;
use crate::connections::node_connection::state::{NativeSettings, NativeState};
use bitcoin::hex::DisplayHex;
use clams_ledger::ConnectionId;
use clams_storage_sqlite::api::ConnectionKind;
use clams_storage_sqlite::api::catalogue::{ConnectionSettings, NwcConnectionConfiguration};
use std::time::{Duration, Instant};

pub(super) type ValidatedNwcState = NativeState<NwcConnectionConfiguration>;

#[doc = r" Most transactions one `list_transactions` page asks for."]
pub(super) const PAGE_SIZE: u8 = clams_source::nwc::MAX_PAGE_RECORDS;

#[doc = r" Longest one relay connect or call may take, within the invocation deadline."]
const OPERATION_TIMEOUT: Duration = Duration::from_secs(30);

pub(super) fn validate_settings(
    settings: &NwcConnectionConfiguration,
) -> Result<(), NwcConnectionError> {
    settings
        .check()
        .map_err(because(NwcConnectionError::InvalidConfiguration))?;
    clams_nwc::relay::RelaySet::new(settings.relays.clone())
        .map_err(because(NwcConnectionError::InvalidConfiguration))?;
    Ok(())
}

pub(super) fn source_owner(
    read: &EngineRead<'_>,
    settings: &NwcConnectionConfiguration,
) -> Result<Option<ConnectionId>, NwcConnectionError> {
    Ok(read.view().nwc_source_owner(settings.source_namespace())?)
}

pub(super) const NATIVE: NativeSettings<NwcConnectionConfiguration, NwcConnectionError> =
    NativeSettings {
        kind: ConnectionKind::Nwc,
        settings: |settings| match settings {
            Some(ConnectionSettings::Nwc(settings)) => Some(settings.as_ref()),
            _ => None,
        },
        validate: validate_settings,
        owner: source_owner,
    };

pub(super) fn status(
    read: &EngineRead<'_>,
    state: &ValidatedNwcState,
) -> Result<super::NwcSyncStatus, NwcConnectionError> {
    let store = &read.engine().store;
    let id = state.connection.id;
    Ok(super::NwcSyncStatus {
        connection_generation: state.connection.generation,
        configuration_revision: state.configuration.revision,
        cursor_created_at: store.nwc_cursor(id)?.map(|cursor| cursor.created_at),
        network: store.nwc_network(id)?,
        transactions: store.nwc_transaction_count(id)?,
        coverage: super::NwcHistoryCoverage::Partial,
    })
}

pub(super) fn relay_settings(
    settings: &NwcConnectionConfiguration,
    additional_root_pem: Option<&[u8]>,
) -> Result<clams_nwc::relay::RelaySettings, NwcConnectionError> {
    let service = lower_hex(settings.namespace.service_pubkey());
    let config = clams_nwc::NwcPublicConfig::new(&service)
        .map_err(because(NwcConnectionError::InvalidConfiguration))?;
    let relays = clams_nwc::relay::RelaySet::new(settings.relays.clone())
        .map_err(because(NwcConnectionError::InvalidConfiguration))?;
    let trust = match additional_root_pem {
        Some(bytes) => clams_nwc::relay::RelayTrust::WebPkiWithAdditional(
            clams_nwc::relay::AdditionalRootPem::parse(bytes)
                .map_err(because(NwcConnectionError::InvalidTransportConfiguration))?,
        ),
        None => clams_nwc::relay::RelayTrust::WebPki,
    };
    let authorization_ttl = clams_source::nwc::AuthorizationTtl::new(300)
        .map_err(because(NwcConnectionError::InvalidConfiguration))?;
    let request_ttl = clams_source::nwc::RequestTtl::new(30)
        .map_err(because(NwcConnectionError::InvalidConfiguration))?;
    let limits = clams_source::nwc::Limits::new(clams_source::nwc::MAX_RESPONSE_BYTES)
        .map_err(because(NwcConnectionError::InvalidConfiguration))?;
    Ok(clams_nwc::relay::RelaySettings::new(
        config,
        relays,
        trust,
        authorization_ttl,
        request_ttl,
        limits,
    ))
}

pub(super) fn relay_selection(
    settings: &clams_nwc::relay::RelaySettings,
) -> Result<clams_nwc::relay::RelaySelection, NwcConnectionError> {
    clams_nwc::relay::RelaySelection::new(0, settings.relays())
        .map_err(because(NwcConnectionError::InvalidTransportConfiguration))
}

pub(super) fn operation_deadline(invocation_deadline: Instant) -> tokio::time::Instant {
    let invocation_deadline = tokio::time::Instant::from_std(invocation_deadline);
    tokio::time::Instant::now()
        .checked_add(OPERATION_TIMEOUT)
        .map_or(invocation_deadline, |deadline| {
            deadline.min(invocation_deadline)
        })
}

fn lower_hex(bytes: [u8; 32]) -> String {
    bytes.to_lower_hex_string()
}
