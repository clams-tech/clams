#![doc = "When each connection kind last finished syncing, derived from its archive state."]

use clams_ledger::ConnectionId;
use clams_source::Timestamp;
use clams_storage_sqlite::api::{ConnectionKind, StorageError};
use clams_storage_sqlite::{PhoenixdDirection, SqliteStorage};

use crate::EngineRead;

#[doc = r" When a connection last finished syncing, as far as its archive records."]
#[non_exhaustive]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LastSync {
    #[doc = r" The archive records completions for this connection and it has none."]
    Never,
    #[doc = r" The connection last finished syncing at this time."]
    At(Timestamp),
    #[doc = r" The archive keeps no completion time for this connection: an unknown connection, or a"]
    #[doc = r" kind whose time lives with its own sync status (Core Lightning, LND, Liquid)."]
    NotRecorded,
}

impl LastSync {
    #[doc = r" A recorded completion time, or [`LastSync::Never`] when none is recorded."]
    #[must_use]
    pub const fn recorded(time: Option<Timestamp>) -> Self {
        match time {
            Some(time) => Self::At(time),
            None => Self::Never,
        }
    }

    #[doc = r" The completion time, when one is known."]
    #[must_use]
    pub const fn time(self) -> Option<Timestamp> {
        match self {
            Self::At(time) => Some(time),
            Self::Never | Self::NotRecorded => None,
        }
    }
}

fn timestamp(seconds: u64) -> Result<Timestamp, StorageError> {
    let seconds = i64::try_from(seconds)
        .map_err(|error| StorageError::backend("converting a stored sync time", error))?;
    Timestamp::new(seconds, 0)
        .map_err(|error| StorageError::backend("converting a stored sync time", error))
}

impl EngineRead<'_> {
    #[doc = r" Returns when an address, xpub, descriptor, NWC, Phoenixd, plugin or statement connection last synced."]
    #[doc = r""]
    #[doc = r" Chain connections report scan completion, NWC the time its stored"]
    #[doc = r" cursor has fetched history through, and statement connections their newest import."]
    #[doc = r" Phoenixd reports the newest native completion or statement import."]
    #[doc = r" Returns [`LastSync::Never`] for a connection that never synced and"]
    #[doc = r" [`LastSync::NotRecorded`] for an unknown connection and the kinds it names."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" Fails when the archive cannot be read or holds a time that is not representable."]
    pub fn connection_last_sync(
        &self,
        connection_id: ConnectionId,
    ) -> Result<LastSync, StorageError> {
        let Some(record) = self.connection(connection_id)? else {
            return Ok(LastSync::NotRecorded);
        };
        let store = &self.engine().store;
        let seconds = match record.kind {
            ConnectionKind::Address | ConnectionKind::XPub | ConnectionKind::Descriptor => store
                .load_scan_frontier(connection_id)?
                .and_then(|stored| stored.completed_at),
            ConnectionKind::Nwc => store
                .nwc_cursor(connection_id)?
                .map(|cursor| cursor.created_at),
            ConnectionKind::Phoenixd => {
                let incoming = store.phoenixd_cursor(connection_id, PhoenixdDirection::Incoming)?;
                let outgoing = store.phoenixd_cursor(connection_id, PhoenixdDirection::Outgoing)?;
                incoming
                    .into_iter()
                    .chain(outgoing)
                    .map(|cursor| cursor.completed_at_ms / 1000)
                    .chain(import_seconds(store, connection_id)?)
                    .max()
            }
            ConnectionKind::Phoenix | ConnectionKind::Custom | ConnectionKind::River => {
                import_seconds(store, connection_id)?
            }
            ConnectionKind::Plugin => store.plugin_last_sync(connection_id)?,
            ConnectionKind::CoreLn | ConnectionKind::Lnd | ConnectionKind::LiquidDescriptor | _ => {
                return Ok(LastSync::NotRecorded);
            }
        };
        Ok(LastSync::recorded(seconds.map(timestamp).transpose()?))
    }

    #[doc = r" Returns the sanitized message and UTC epoch seconds of the connection's last failed sync, if any."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" Fails when storage cannot be read."]
    pub fn connection_last_sync_error(
        &self,
        connection_id: ConnectionId,
    ) -> Result<Option<(String, i64)>, StorageError> {
        self.view().connection_last_sync_error(connection_id)
    }
}

fn import_seconds(
    store: &SqliteStorage,
    connection_id: ConnectionId,
) -> Result<Option<u64>, StorageError> {
    store
        .statement_last_imported_millis(connection_id)?
        .map(|millis| u64::try_from(millis / 1000))
        .transpose()
        .map_err(|error| StorageError::backend("converting a statement import time", error))
}
