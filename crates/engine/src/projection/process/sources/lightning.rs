#![doc = r" Root process selection of the LND, Core Lightning, NWC and Phoenixd archives."]

use super::State;
use crate::projection::{self, ArchivedLightningOptions, ProjectionError};
use clams_journal::lightning::Network;
use clams_ledger::ConnectionId;
use clams_storage_sqlite::api::ConnectionKind;
use clams_storage_sqlite::api::StorageError;
use clams_storage_sqlite::api::catalogue::ConnectionSettings;

const fn nwc_network(network: clams_source::BitcoinNetwork) -> Network {
    match network {
        clams_source::BitcoinNetwork::Bitcoin => Network::Bitcoin,
        clams_source::BitcoinNetwork::Testnet => Network::Testnet,
        clams_source::BitcoinNetwork::Testnet4 => Network::Testnet4,
        clams_source::BitcoinNetwork::Signet => Network::Signet,
        clams_source::BitcoinNetwork::Regtest => Network::Regtest,
    }
}

const fn phoenixd_network(network: bitcoin::Network) -> Network {
    match network {
        bitcoin::Network::Bitcoin => Network::Bitcoin,
        bitcoin::Network::Testnet => Network::Testnet,
        bitcoin::Network::Testnet4 => Network::Testnet4,
        bitcoin::Network::Signet => Network::Signet,
        bitcoin::Network::Regtest => Network::Regtest,
    }
}

impl State<'_> {
    #[doc = r" Selects the connection for planning when its archive holds records."]
    pub(super) fn lightning_member(
        &mut self,
        descriptor: &crate::connections::ConnectionDescriptor,
    ) -> Result<(), ProjectionError> {
        let id = descriptor.connection.id;
        let kind = descriptor.connection.kind;
        let settings = descriptor
            .configuration
            .as_ref()
            .and_then(|record| record.configuration.settings.as_ref());
        if let Some(accounts) = crate::connection_policy::accounts::stored(self.input.read, id)
            .map_err(ProjectionError::SourceStorage)?
        {
            self.lightning.record_accounts(id, accounts);
        }
        let plan = match (kind, settings) {
            (ConnectionKind::CoreLn, Some(ConnectionSettings::CoreLn(_)) | None)
            | (ConnectionKind::Lnd, Some(ConnectionSettings::Lnd(_)) | None) => {
                crate::connections::node_connection::archive_plan::archive_plan(
                    self.input.engine,
                    self.input.read,
                    id,
                )?
            }
            (ConnectionKind::Nwc, Some(ConnectionSettings::Nwc(_))) => {
                return self.nwc_member(id);
            }
            (ConnectionKind::Phoenixd, Some(ConnectionSettings::Phoenixd(settings))) => {
                return self.phoenixd_member(id, settings);
            }
            (ConnectionKind::Custom, _) => crate::connections::lightning_csv::archive::plan(
                self.input.engine,
                self.input.read,
                descriptor,
            )?,
            _ => None,
        };
        if let Some(plan) = plan {
            self.lightning.add_archive(plan)?;
        }
        Ok(())
    }

    fn nwc_member(&mut self, id: ConnectionId) -> Result<(), ProjectionError> {
        let store = &self.input.engine.store;
        if store
            .nwc_transaction_count(id)
            .map_err(ProjectionError::SourceStorage)?
            == 0
        {
            return Ok(());
        }
        let network = store
            .nwc_network(id)
            .map_err(ProjectionError::SourceStorage)?
            .ok_or_else(|| {
                ProjectionError::SourceStorage(StorageError::Corruption(
                    "NWC transactions are stored without the network the wallet reported".into(),
                ))
            })?;
        let asset = crate::connections::bitcoin_asset::registered_native_bitcoin_asset(
            self.input.read,
            ProjectionError::SourceStorage,
        )?;
        let policy = self
            .input
            .read
            .connection_policy(id)
            .map_err(ProjectionError::SourceStorage)?
            .map(|stored| stored.policy.nwc_receipts)
            .unwrap_or_default();
        let (chart, user_rules) =
            crate::connection_policy::accounts::chart_and_rules(self.input.read, id)?;
        let options = ArchivedLightningOptions::standard_v1(
            nwc_network(network),
            asset,
            &[id],
            (&chart, user_rules),
            clams_source::CURRENT_DECODER_VERSION,
        )
        .map_err(ProjectionError::StandardRules)?;
        self.lightning.add_nwc(id, options, policy)
    }

    fn phoenixd_member(
        &mut self,
        id: ConnectionId,
        settings: &clams_storage_sqlite::api::catalogue::PhoenixdConnectionConfiguration,
    ) -> Result<(), ProjectionError> {
        if self
            .input
            .engine
            .store
            .phoenixd_payment_count(id)
            .map_err(ProjectionError::SourceStorage)?
            == 0
        {
            return Ok(());
        }
        let asset = crate::connections::bitcoin_asset::registered_native_bitcoin_asset(
            self.input.read,
            ProjectionError::SourceStorage,
        )?;
        self.lightning
            .add_phoenixd(id, phoenixd_network(settings.network), asset)
    }

    #[doc = r" Plans every selected connection and keeps the issues it raised."]
    pub(super) fn finish_lightning(&mut self) -> Result<(), ProjectionError> {
        let previous = self
            .scope
            .as_ref()
            .map_or(&[][..], projection::dirty::Scope::previous_link_keys);
        let planned = projection::lightning_units::plan(
            self.input.engine,
            &self.lightning,
            self.input.sorter,
            self.input.lightning_dirty,
            previous,
            self.input.cancellation,
        )?;
        self.unit_issues.extend(planned.issues);
        self.lightning_hash_units = planned.hash_units;
        Ok(())
    }
}
