#![doc = "Phoenixd connection settings validation and source owner."]

use super::{PhoenixdConnectionError, PhoenixdHistoryCoverage, PhoenixdSyncStatus};
use crate::EngineRead;
use crate::cause::because;
use crate::connections::node_connection::state::{NativeSettings, NativeState, node_source_owner};
use clams_ledger::ConnectionId;
use clams_storage_sqlite::PhoenixdDirection;
use clams_storage_sqlite::api::ConnectionKind;
use clams_storage_sqlite::api::catalogue::{ConnectionSettings, PhoenixdConnectionConfiguration};

pub(super) type PhoenixdState = NativeState<PhoenixdConnectionConfiguration>;

pub(super) fn validate_settings(
    settings: &PhoenixdConnectionConfiguration,
) -> Result<(), PhoenixdConnectionError> {
    settings
        .check()
        .map_err(because(PhoenixdConnectionError::InvalidConfiguration))?;
    clams_phoenixd::Endpoint::parse(&settings.endpoint)
        .map_err(crate::connections::ConfigurationRejection::caused(
            clams_storage_sqlite::api::catalogue::ConfigurationReason::field(
                "endpoint",
                clams_storage_sqlite::api::catalogue::FieldProblem::Format {
                    expected: "a Phoenixd http(s) API URL",
                },
            ),
        ))
        .map_err(because(PhoenixdConnectionError::InvalidConfiguration))?;
    Ok(())
}

pub(super) fn source_owner(
    read: &EngineRead<'_>,
    settings: &PhoenixdConnectionConfiguration,
) -> Result<Option<ConnectionId>, PhoenixdConnectionError> {
    node_source_owner(read, settings.source_namespace())
}

pub(super) const NATIVE: NativeSettings<PhoenixdConnectionConfiguration, PhoenixdConnectionError> =
    NativeSettings {
        kind: ConnectionKind::Phoenixd,
        settings: |settings| match settings {
            Some(ConnectionSettings::Phoenixd(settings)) => Some(settings.as_ref()),
            _ => None,
        },
        validate: validate_settings,
        owner: source_owner,
    };

pub(super) fn status(
    read: &EngineRead<'_>,
    state: &PhoenixdState,
) -> Result<PhoenixdSyncStatus, PhoenixdConnectionError> {
    let store = &read.engine().store;
    let id = state.connection.id;
    let cursor = |direction| {
        store
            .phoenixd_cursor(id, direction)
            .map(|cursor| cursor.map(|cursor| cursor.completed_at_ms))
    };
    Ok(PhoenixdSyncStatus {
        connection_generation: state.connection.generation,
        configuration_revision: state.configuration.revision,
        incoming_cursor_millis: cursor(PhoenixdDirection::Incoming)?,
        outgoing_cursor_millis: cursor(PhoenixdDirection::Outgoing)?,
        payments: store.phoenixd_payment_count(id)?,
        coverage: PhoenixdHistoryCoverage::Partial,
    })
}
