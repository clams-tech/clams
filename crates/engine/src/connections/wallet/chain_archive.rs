#![doc = "Reads the chain archive scope and records of an xpub or descriptor connection."]

use super::{
    config::{require_canonical_settings, require_wallet},
    error::WalletConnectionError,
};
use crate::{
    Engine,
    connections::chain_archive::{ChainArchiveScope, HistoryCoverage, OwnershipRule},
};
use clams_ledger::ConnectionId;

impl Engine {
    #[doc = "Reads the archive scope of an xpub or descriptor connection, if it has one."]
    #[doc = ""]
    #[doc = "# Errors"]
    #[doc = "Fails when the connection or its archive cannot be read."]
    pub(crate) fn wallet_chain_scope(
        &self,
        connection_id: ConnectionId,
    ) -> Result<Option<ChainArchiveScope>, WalletConnectionError> {
        let Some(stored) = self.store.load_scan_frontier(connection_id)? else {
            return Ok(None);
        };
        let read = self.read()?;
        let descriptor = read
            .connection_descriptor(connection_id)?
            .ok_or(WalletConnectionError::MissingConnection)?;
        let (_, configuration) = require_wallet(descriptor)?;
        let wallet = require_canonical_settings(&configuration.configuration)?;
        Ok(Some(ChainArchiveScope::new(
            connection_id,
            wallet.network,
            OwnershipRule::ScriptsWithHistory,
            HistoryCoverage::of(stored.frontier.coverage),
        )))
    }
}
