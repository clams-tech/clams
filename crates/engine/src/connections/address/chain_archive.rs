#![doc = "Reads the chain archive scope of an Address connection."]

use super::{
    AddressConnectionError,
    config::{address_settings, require_address},
};
use crate::{
    Engine,
    connections::chain_archive::{ChainArchiveScope, OwnershipRule},
};
use clams_ledger::ConnectionId;

impl Engine {
    #[doc = "Reads the archive scope of an Address connection, if it has one."]
    #[doc = ""]
    #[doc = "# Errors"]
    #[doc = "Fails when the connection or its archive cannot be read."]
    pub(crate) fn address_chain_scope(
        &self,
        connection_id: ConnectionId,
    ) -> Result<Option<ChainArchiveScope>, AddressConnectionError> {
        let Some(coverage) =
            crate::onchain_csv::chain_history_coverage(&self.store, connection_id)?
        else {
            return Ok(None);
        };
        let read = self.read()?;
        let descriptor = read
            .connection_descriptor(connection_id)?
            .ok_or(AddressConnectionError::MissingConnection)?;
        let (_, configuration) = require_address(descriptor)?;
        let settings = address_settings(&configuration.configuration)?;
        Ok(Some(ChainArchiveScope::new(
            connection_id,
            settings.network,
            OwnershipRule::EveryScript,
            coverage,
        )))
    }
}
