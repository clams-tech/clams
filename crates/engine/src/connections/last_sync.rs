#![doc = "When each connection kind last finished syncing, derived from its archive state."]

use clams_ledger::ConnectionId;
use clams_source::Timestamp;
use clams_storage_sqlite::api::{ConnectionKind, StorageError};
use clams_storage_sqlite::{PhoenixdDirection, SqliteStorage};

use crate::EngineRead;

fn timestamp(seconds: u64) -> Result<Timestamp, StorageError> {
    let seconds = i64::try_from(seconds)
        .map_err(|error| StorageError::backend("converting a stored sync time", error))?;
    Timestamp::new(seconds, 0)
        .map_err(|error| StorageError::backend("converting a stored sync time", error))
}

impl EngineRead<'_> {
    #[doc = r" Returns when an address, xpub, descriptor, NWC, Phoenixd or statement connection last synced."]
    #[doc = r""]
    #[doc = r" Chain connections report scan completion, NWC the time its stored"]
    #[doc = r" cursor has fetched history through, and statement connections their newest import."]
    #[doc = r" Phoenixd reports the newest native completion or statement import."]
    #[doc = r" Returns `None` for an unknown connection, one that never synced, and kinds whose"]
    #[doc = r" status lives with their own sync status (Core Lightning, LND, Liquid)."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" Fails when the archive cannot be read or holds a time that is not representable."]
    pub fn connection_last_sync(
        &self,
        connection_id: ConnectionId,
    ) -> Result<Option<Timestamp>, StorageError> {
        let Some(record) = self.connection(connection_id)? else {
            return Ok(None);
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
                    .map(|cursor| cursor.completed_at / 1000)
                    .chain(import_seconds(store, connection_id)?)
                    .max()
            }
            ConnectionKind::Phoenix | ConnectionKind::Custom | ConnectionKind::River => {
                import_seconds(store, connection_id)?
            }
            ConnectionKind::CoreLn
            | ConnectionKind::Lnd
            | ConnectionKind::LiquidDescriptor
            | ConnectionKind::Plugin => None,
        };
        seconds.map(timestamp).transpose()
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
