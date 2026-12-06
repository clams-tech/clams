#![doc = "Core Lightning connection configuration validation and its failure mapping."]

use super::CoreLnConnectionError;
use crate::cause::{Caused, because};
use crate::connections::ConfigurationRejection;
use crate::connections::node_connection::{
    CommonNodeFailure, NodeFailure,
    state::{NativeSettings, NativeState, node_source_owner},
};
use crate::{EngineRead, connections::SyncAdmissionError};
use clams_ledger::ConnectionId;
use clams_storage_sqlite::api::ConnectionKind;
use clams_storage_sqlite::api::catalogue::{
    ConfigurationReason, ConfigurationRule, ConnectionSettings, CoreLnConnectionConfiguration,
    CoreLnTransport, FieldProblem,
};

const fn endpoint(expected: &'static str) -> ConfigurationReason {
    ConfigurationReason::field("endpoint", FieldProblem::Format { expected })
}

pub(crate) type ValidatedCoreLnState = NativeState<CoreLnConnectionConfiguration>;

impl From<CommonNodeFailure> for CoreLnConnectionError {
    fn from(failure: CommonNodeFailure) -> Self {
        match failure {
            CommonNodeFailure::MissingConnection => Self::MissingConnection,
            CommonNodeFailure::WrongConnectionKind => Self::WrongConnectionKind,
            CommonNodeFailure::InactiveConnection => Self::InactiveConnection,
            CommonNodeFailure::MissingConfiguration => Self::MissingConfiguration,
            CommonNodeFailure::SourceScopeOwnershipConflict(owner) => {
                Self::SourceScopeOwnershipConflict(owner)
            }
            CommonNodeFailure::StaleSession => Self::StaleSession,
        }
    }
}

impl NodeFailure for CoreLnConnectionError {
    fn admission(&self) -> Option<&SyncAdmissionError> {
        if let Self::SyncAdmission(admission) = self {
            Some(admission)
        } else {
            None
        }
    }
}

pub(super) fn validate_settings(
    settings: &CoreLnConnectionConfiguration,
) -> Result<(), CoreLnConnectionError> {
    settings
        .check()
        .map_err(because(CoreLnConnectionError::InvalidConfiguration))?;
    match settings.transport {
        CoreLnTransport::Rest => {
            clams_cln::Endpoint::parse(&settings.endpoint)
                .map_err(ConfigurationRejection::caused(endpoint(
                    "a CLN REST https URL",
                )))
                .map_err(because(CoreLnConnectionError::InvalidConfiguration))?;
        }
        CoreLnTransport::Commando => {
            let parsed = clams_cln::CommandoEndpoint::parse(&settings.endpoint)
                .map_err(ConfigurationRejection::caused(endpoint(
                    "a Commando address of the form node_id@host:port",
                )))
                .map_err(because(CoreLnConnectionError::InvalidConfiguration))?;
            if parsed.node_id() != settings.node_id {
                return Err(CoreLnConnectionError::InvalidConfiguration.with_cause(
                    crate::cause::CauseSource::new(ConfigurationReason::from(
                        ConfigurationRule::CommandoNodeIdMismatch,
                    )),
                ));
            }
        }
        _ => return Err(CoreLnConnectionError::InvalidConfiguration),
    }
    Ok(())
}

pub(super) const NATIVE: NativeSettings<CoreLnConnectionConfiguration, CoreLnConnectionError> =
    NativeSettings {
        kind: ConnectionKind::CoreLn,
        settings: |settings| match settings {
            Some(ConnectionSettings::CoreLn(settings)) => Some(settings),
            _ => None,
        },
        validate: validate_settings,
        owner: |read, settings| node_source_owner(read, settings.source_namespace()),
    };

pub(crate) fn validated_core_ln_state(
    read: &EngineRead<'_>,
    connection_id: ConnectionId,
) -> Result<ValidatedCoreLnState, CoreLnConnectionError> {
    NATIVE.validated(read, connection_id)
}
