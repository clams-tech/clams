#![doc = "Connection kind check and validated state of a native-archive family."]

use super::{NodeFailure, ReservedSourceOwner};
use crate::{EngineRead, connections::ConnectionDescriptor};
use clams_ledger::ConnectionId;
use clams_storage_sqlite::api::catalogue::{
    ConnectionConfigurationRecord, ConnectionSettings, LightningNodeSourceNamespace,
};
use clams_storage_sqlite::api::{ConnectionKind, ConnectionRecord, ConnectionState, StorageError};

pub(crate) fn require_connection_kind<E: NodeFailure>(
    descriptor: ConnectionDescriptor,
    kind: ConnectionKind,
) -> Result<(ConnectionRecord, ConnectionConfigurationRecord), E> {
    if descriptor.connection.kind != kind {
        return Err(E::wrong_connection_kind());
    }
    if descriptor.connection.state != ConnectionState::Active {
        return Err(E::inactive_connection());
    }
    let configuration = descriptor
        .configuration
        .ok_or_else(E::missing_configuration)?;
    Ok((descriptor.connection, configuration))
}

#[doc = r" The validated connection, configuration and typed settings of a native-archive family."]
#[derive(Clone, Eq, PartialEq)]
pub(crate) struct NativeState<S> {
    pub(crate) connection: ConnectionRecord,
    pub(crate) configuration: ConnectionConfigurationRecord,
    pub(crate) settings: S,
}

#[doc = r" How one native-archive family reads, checks and attributes its typed settings."]
pub(crate) struct NativeSettings<S, E> {
    pub(crate) kind: ConnectionKind,
    pub(crate) settings: fn(&Option<ConnectionSettings>) -> Option<&S>,
    pub(crate) validate: fn(&S) -> Result<(), E>,
    pub(crate) owner: fn(&EngineRead<'_>, &S) -> Result<Option<ConnectionId>, E>,
}

impl<S: Clone + Eq, E: NodeFailure> NativeSettings<S, E> {
    #[doc = r" Reads one connection's descriptor, typed settings and namespace owner."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" Rejects a missing, wrong-kind, inactive or unconfigured connection, invalid settings, or a"]
    #[doc = r" source namespace reserved to another connection."]
    pub(crate) fn validated(
        &self,
        read: &EngineRead<'_>,
        connection_id: ConnectionId,
    ) -> Result<NativeState<S>, E> {
        let descriptor = read
            .connection_descriptor(connection_id)?
            .ok_or_else(E::missing_connection)?;
        let (connection, configuration) = require_connection_kind::<E>(descriptor, self.kind)?;
        let settings = (self.settings)(&configuration.configuration.settings)
            .ok_or_else(E::missing_configuration)?
            .clone();
        (self.validate)(&settings)?;
        let owner = (self.owner)(read, &settings)?;
        if owner != Some(connection_id) {
            return Err(E::source_scope_ownership_conflict(
                ReservedSourceOwner::lookup(read, owner)?,
            ));
        }
        Ok(NativeState {
            connection,
            configuration,
            settings,
        })
    }

    #[doc = r" Rereads a captured state and rejects any change since it was captured."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" Fails like [`Self::validated`], or with the stale-session failure when anything differs."]
    pub(crate) fn recheck(
        &self,
        read: &EngineRead<'_>,
        captured: &NativeState<S>,
    ) -> Result<NativeState<S>, E> {
        let current = self.validated(read, captured.connection.id)?;
        if current != *captured {
            return Err(E::stale_session());
        }
        Ok(current)
    }
}

pub(crate) fn node_source_owner<E: NodeFailure>(
    read: &EngineRead<'_>,
    namespace: Result<LightningNodeSourceNamespace, StorageError>,
) -> Result<Option<ConnectionId>, E> {
    Ok(read.view().lightning_node_source_owner(&namespace?)?)
}
