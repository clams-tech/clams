#![doc = r" Rejects registering an existing connection identity."]

use crate::Engine;
use clams_ledger::ConnectionId;
use clams_storage_sqlite::api::QuotedText;
use clams_storage_sqlite::api::{ConnectionKind, StorageError};
use std::fmt;

use super::RegisterConnectionRequest;

#[doc = r" A connection with the requested identity already exists."]
#[doc = r""]
#[doc = r" The message names the existing connection's kind and label so the caller can"]
#[doc = r" choose another identity. Identities are never reused."]
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ConnectionRegistrationConflict {
    connection: ConnectionId,
    kind: ConnectionKind,
    label: Option<String>,
}

impl ConnectionRegistrationConflict {
    #[doc = r" The existing connection identity."]
    #[must_use]
    pub const fn connection(&self) -> ConnectionId {
        self.connection
    }

    #[doc = r" The existing connection's kind."]
    #[must_use]
    pub const fn kind(&self) -> ConnectionKind {
        self.kind
    }

    #[doc = r" The existing connection's label, when its configuration is retained."]
    #[must_use]
    pub fn label(&self) -> Option<&str> {
        self.label.as_deref()
    }
}

impl fmt::Display for ConnectionRegistrationConflict {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            formatter,
            "connection {} already exists as a {} connection",
            self.connection,
            self.kind.as_str()
        )?;
        if let Some(label) = &self.label {
            write!(formatter, " labelled \"{}\"", QuotedText(label))?;
        }
        formatter.write_str("; connection identities are never reused")
    }
}

impl std::error::Error for ConnectionRegistrationConflict {}

#[doc = r" Why a connection registration was rejected."]
#[non_exhaustive]
#[derive(Debug, thiserror::Error)]
pub enum ConnectionRegistrationError {
    #[doc = r" The identity already belongs to a connection."]
    #[error(transparent)]
    Conflict(#[from] Box<ConnectionRegistrationConflict>),
    #[doc = r" The label is out of bounds or storage failed."]
    #[error(transparent)]
    Storage(#[from] StorageError),
}

#[doc = r" Names the existing connection when a registration names an identity that is already retained."]
pub(super) fn existing_conflict(
    engine: &Engine,
    request: &RegisterConnectionRequest,
) -> Result<Option<Box<ConnectionRegistrationConflict>>, StorageError> {
    let read = engine.read()?;
    let Some(existing) = read.connection_descriptor(request.connection_id)? else {
        return Ok(None);
    };
    let configuration = existing
        .configuration
        .as_ref()
        .map(|record| &record.configuration);
    Ok(Some(Box::new(ConnectionRegistrationConflict {
        connection: request.connection_id,
        kind: existing.connection.kind,
        label: configuration.map(|configuration| configuration.label.clone()),
    })))
}
