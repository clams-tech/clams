#![doc = r" Asset and connection metadata of the account balances report."]

use crate::{AssetMetadata, ConnectionMetadata, MetadataError};
use clams_ledger::{AssetId, ConnectionId, Instrument};
use std::collections::{BTreeMap, btree_map::Entry};

#[doc = r" Display metadata independent of chart-owned account definitions."]
#[doc = r""]
#[doc = r" Callers bound these already materialized input collections at ingestion."]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AccountBalanceMetadata {
    assets: BTreeMap<AssetId, AssetMetadata>,
    connections: BTreeMap<ConnectionId, ConnectionMetadata>,
    instrument_labels: BTreeMap<Instrument, String>,
}

impl AccountBalanceMetadata {
    #[doc = r" Constructs a snapshot, rejecting duplicate IDs even for identical values."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" Returns [`MetadataError`] for duplicate asset or connection IDs."]
    pub fn try_new(
        assets: Vec<AssetMetadata>,
        connections: Vec<ConnectionMetadata>,
    ) -> Result<Self, MetadataError> {
        let mut asset_map = BTreeMap::new();
        for asset in assets {
            let asset_id = asset.id();
            match asset_map.entry(asset_id) {
                Entry::Vacant(entry) => {
                    entry.insert(asset);
                }
                Entry::Occupied(_) => return Err(MetadataError::DuplicateAssetId { asset_id }),
            }
        }
        let mut connection_map = BTreeMap::new();
        for connection in connections {
            let connection_id = connection.id();
            match connection_map.entry(connection_id) {
                Entry::Vacant(entry) => {
                    entry.insert(connection);
                }
                Entry::Occupied(_) => {
                    return Err(MetadataError::DuplicateConnectionId { connection_id });
                }
            }
        }
        Ok(Self {
            assets: asset_map,
            connections: connection_map,
            instrument_labels: BTreeMap::new(),
        })
    }

    #[doc = r" Looks up asset display and precise-unit metadata."]
    #[must_use]
    pub fn asset(&self, id: AssetId) -> Option<&AssetMetadata> {
        self.assets.get(&id)
    }

    #[doc = r" Looks up connection display metadata."]
    #[must_use]
    pub fn connection(&self, id: ConnectionId) -> Option<&ConnectionMetadata> {
        self.connections.get(&id)
    }

    #[doc = r" The same metadata with the labels sources reported for their instruments."]
    #[must_use]
    pub fn with_instrument_labels(mut self, labels: BTreeMap<Instrument, String>) -> Self {
        self.instrument_labels = labels;
        self
    }

    #[doc = r" Looks up the label a source reported for an instrument."]
    #[must_use]
    pub fn instrument_label(&self, instrument: &Instrument) -> Option<&str> {
        self.instrument_labels.get(instrument).map(String::as_str)
    }
}
