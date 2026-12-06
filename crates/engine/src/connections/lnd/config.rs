#![doc = "LND connection configuration validation and its failure mapping."]

use super::{LndConnectionError, LndSelectionError};
use crate::cause::because;
use crate::connections::ConfigurationRejection;
use crate::connections::node_connection::{
    CommonNodeFailure, NodeFailure,
    state::{NativeSettings, NativeState, node_source_owner},
};
use crate::{EngineRead, connections::SyncAdmissionError};
use clams_ledger::ConnectionId;
use clams_storage_sqlite::api::ConnectionKind;
use clams_storage_sqlite::api::catalogue::{
    ConfigurationReason, ConnectionSettings, FieldProblem, LndConnectionConfiguration, LndTransport,
};

pub(super) use super::client::{client, ensure_sync_context, lnc_client};

const fn endpoint(expected: &'static str) -> ConfigurationReason {
    ConfigurationReason::field("endpoint", FieldProblem::Format { expected })
}

pub(crate) type ValidatedLndState = NativeState<LndConnectionConfiguration>;

impl From<CommonNodeFailure> for LndConnectionError {
    fn from(failure: CommonNodeFailure) -> Self {
        match failure {
            CommonNodeFailure::MissingConnection => LndSelectionError::MissingConnection.into(),
            CommonNodeFailure::WrongConnectionKind => LndSelectionError::WrongConnectionKind.into(),
            CommonNodeFailure::InactiveConnection => LndSelectionError::InactiveConnection.into(),
            CommonNodeFailure::MissingConfiguration => {
                LndSelectionError::MissingConfiguration.into()
            }
            CommonNodeFailure::SourceScopeOwnershipConflict(owner) => {
                Self::SourceScopeOwnershipConflict(owner)
            }
            CommonNodeFailure::StaleSession => Self::StaleSession,
        }
    }
}

impl NodeFailure for LndConnectionError {
    fn admission(&self) -> Option<&SyncAdmissionError> {
        if let Self::SyncAdmission(admission) = self {
            Some(admission)
        } else {
            None
        }
    }
}

pub(super) fn validate_settings(
    settings: &LndConnectionConfiguration,
) -> Result<(), LndConnectionError> {
    settings
        .check()
        .map_err(because(LndConnectionError::InvalidConfiguration))?;
    match settings.transport {
        LndTransport::Rest => clams_lnd::Endpoint::parse(&settings.endpoint)
            .map(drop)
            .map_err(ConfigurationRejection::caused(endpoint(
                "an LND REST https URL",
            ))),
        LndTransport::Grpc => clams_lnd::grpc::GrpcEndpoint::parse(&settings.endpoint)
            .map(drop)
            .map_err(ConfigurationRejection::caused(endpoint(
                "an LND gRPC https URL",
            ))),
        LndTransport::Lnc => {
            clams_lnd::grpc::LncPairingCredentials::validate_server_host(&settings.endpoint)
                .map_err(ConfigurationRejection::caused(endpoint(
                    "an LNC mailbox host:port",
                )))
        }
        _ => return Err(LndConnectionError::InvalidConfiguration),
    }
    .map_err(because(LndConnectionError::InvalidConfiguration))
}

pub(super) const NATIVE: NativeSettings<LndConnectionConfiguration, LndConnectionError> =
    NativeSettings {
        kind: ConnectionKind::Lnd,
        settings: |settings| match settings {
            Some(ConnectionSettings::Lnd(settings)) => Some(settings),
            _ => None,
        },
        validate: validate_settings,
        owner: |read, settings| node_source_owner(read, settings.source_namespace()),
    };

pub(crate) fn validated_lnd_state(
    read: &EngineRead<'_>,
    connection_id: ConnectionId,
) -> Result<ValidatedLndState, LndConnectionError> {
    NATIVE.validated(read, connection_id)
}
