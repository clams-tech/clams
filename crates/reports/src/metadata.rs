#![doc = r" Validated, immutable display metadata used by report projections."]

use std::collections::BTreeMap;
use std::collections::btree_map::Entry;

use clams_chart::ChartOfAccounts;
use clams_ledger::{AccountId, AssetId, ConnectionId, Instrument};

#[doc = r" The maximum UTF-8 byte length of a report metadata text field."]
pub const MAX_METADATA_TEXT_BYTES: usize = 1_024;

use clams_ledger::MAX_PRECISION;

#[doc = r" Validated display metadata for a ledger account."]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AccountMetadata {
    id: AccountId,
    label: String,
}

impl AccountMetadata {
    #[doc = r" Validates and constructs account metadata."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r""]
    #[doc = r" Returns [`MetadataError`] when `label` is empty, untrimmed, contains a"]
    #[doc = r" Unicode control character, or exceeds [`MAX_METADATA_TEXT_BYTES`]."]
    pub fn try_new(id: AccountId, label: &str) -> Result<Self, MetadataError> {
        validate_text(label, "account metadata", "label")?;
        Ok(Self {
            id,
            label: label.to_owned(),
        })
    }

    #[doc = r" Returns the ledger account identifier."]
    #[must_use]
    pub const fn id(&self) -> AccountId {
        self.id
    }

    #[doc = r" Returns the account display label."]
    #[must_use]
    pub fn label(&self) -> &str {
        &self.label
    }
}

#[doc = r" Validated display metadata for a wallet connection."]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConnectionMetadata {
    network: Option<String>,
    id: ConnectionId,
    label: String,
    deleted: bool,
}

impl ConnectionMetadata {
    #[doc = r" Validates and constructs connection metadata."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r""]
    #[doc = r" Returns [`MetadataError`] when `label` is empty, untrimmed, contains a"]
    #[doc = r" Unicode control character, or exceeds [`MAX_METADATA_TEXT_BYTES`]."]
    pub fn try_new(id: ConnectionId, label: &str) -> Result<Self, MetadataError> {
        validate_text(label, "connection metadata", "label")?;
        Ok(Self {
            id,
            label: label.to_owned(),
            deleted: false,
            network: None,
        })
    }

    #[doc = r" Validates and constructs metadata which explicitly records deletion state."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r""]
    #[doc = r" Returns [`MetadataError`] under the same label rules as [`Self::try_new`]."]
    pub fn try_new_with_deleted(
        id: ConnectionId,
        label: &str,
        deleted: bool,
    ) -> Result<Self, MetadataError> {
        let mut metadata = Self::try_new(id, label)?;
        metadata.deleted = deleted;
        Ok(metadata)
    }

    #[doc = r" Attaches the retained network, preserving absent network authority explicitly."]
    #[doc = r" # Errors"]
    #[doc = r" Rejects empty, untrimmed, control-bearing or oversized network text."]
    pub fn with_network(mut self, network: Option<&str>) -> Result<Self, MetadataError> {
        if let Some(network) = network {
            validate_text(network, "connection metadata", "network")?;
        }
        self.network = network.map(str::to_owned);
        Ok(self)
    }

    #[doc = r" Returns the retained source network, absent when the source supplied none."]
    #[must_use]
    pub fn network(&self) -> Option<&str> {
        self.network.as_deref()
    }

    #[doc = r" Returns the wallet connection identifier."]
    #[must_use]
    pub const fn id(&self) -> ConnectionId {
        self.id
    }

    #[doc = r" Returns the connection display label."]
    #[must_use]
    pub fn label(&self) -> &str {
        &self.label
    }

    #[doc = r" Reports whether this label came from a durable deleted-connection tombstone."]
    #[must_use]
    pub const fn is_deleted(&self) -> bool {
        self.deleted
    }
}

#[doc = r" Validated display and unit metadata for a ledger asset."]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AssetMetadata {
    id: AssetId,
    code: String,
    unit: String,
    precision: u8,
}

impl AssetMetadata {
    #[doc = r" Validates and constructs asset metadata."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r""]
    #[doc = r" Returns [`MetadataError`] when `code` or `unit` is empty, untrimmed,"]
    #[doc = r" contains a Unicode control character, or exceeds"]
    #[doc = r" [`MAX_METADATA_TEXT_BYTES`]. Also returns an error when `precision` is"]
    #[doc = r" greater than 28."]
    pub fn try_new(
        id: AssetId,
        code: &str,
        unit: &str,
        precision: u8,
    ) -> Result<Self, MetadataError> {
        validate_text(code, "asset metadata", "code")?;
        validate_text(unit, "asset metadata", "unit")?;
        if precision > MAX_PRECISION {
            return Err(MetadataError::AssetPrecisionTooHigh {
                asset_id: id,
                precision,
                max_precision: MAX_PRECISION,
            });
        }
        Ok(Self {
            id,
            code: code.to_owned(),
            unit: unit.to_owned(),
            precision,
        })
    }

    #[doc = r" Returns the ledger asset identifier."]
    #[must_use]
    pub const fn id(&self) -> AssetId {
        self.id
    }

    #[doc = r" Returns the asset code used in reports."]
    #[must_use]
    pub fn code(&self) -> &str {
        &self.code
    }

    #[doc = r" Returns the unit name used in reports."]
    #[must_use]
    pub fn unit(&self) -> &str {
        &self.unit
    }

    #[doc = r" Returns the number of supported fractional decimal places."]
    #[must_use]
    pub const fn precision(&self) -> u8 {
        self.precision
    }
}

#[doc = r" An immutable metadata snapshot used to project ledger journals into reports."]
#[doc = r""]
#[doc = r" Construction accepts already materialized collections and intentionally"]
#[doc = r" imposes no item-count limit. Callers ingesting external data must bound the"]
#[doc = r" collections before materializing and passing them here."]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReportMetadata {
    accounts: BTreeMap<AccountId, AccountMetadata>,
    assets: BTreeMap<AssetId, AssetMetadata>,
    connections: BTreeMap<ConnectionId, ConnectionMetadata>,
    instrument_labels: BTreeMap<Instrument, String>,
}

impl ReportMetadata {
    #[doc = r" Builds an immutable metadata snapshot and rejects every duplicate ID."]
    #[doc = r""]
    #[doc = r" Duplicate definitions are rejected even when their values are"]
    #[doc = r" identical; no input entry silently overwrites another."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r""]
    #[doc = r" Returns [`MetadataError`] for the first duplicate ID in collection"]
    #[doc = r" order."]
    pub fn try_new(
        accounts: Vec<AccountMetadata>,
        assets: Vec<AssetMetadata>,
        connections: Vec<ConnectionMetadata>,
    ) -> Result<Self, MetadataError> {
        let mut account_map = BTreeMap::new();
        for account in accounts {
            let account_id = account.id();
            match account_map.entry(account_id) {
                Entry::Vacant(entry) => {
                    entry.insert(account);
                }
                Entry::Occupied(_) => {
                    return Err(MetadataError::DuplicateAccountId { account_id });
                }
            }
        }

        let mut asset_map = BTreeMap::new();
        for asset in assets {
            let asset_id = asset.id();
            match asset_map.entry(asset_id) {
                Entry::Vacant(entry) => {
                    entry.insert(asset);
                }
                Entry::Occupied(_) => {
                    return Err(MetadataError::DuplicateAssetId { asset_id });
                }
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
            accounts: account_map,
            assets: asset_map,
            connections: connection_map,
            instrument_labels: BTreeMap::new(),
        })
    }

    #[doc = r" Looks up account metadata by its stable ledger identifier."]
    #[must_use]
    pub fn account(&self, id: AccountId) -> Option<&AccountMetadata> {
        self.accounts.get(&id)
    }

    #[doc = r" Looks up asset metadata by its stable ledger identifier."]
    #[must_use]
    pub fn asset(&self, id: AssetId) -> Option<&AssetMetadata> {
        self.assets.get(&id)
    }

    #[doc = r" Looks up connection metadata by its stable ledger identifier."]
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

    #[doc = " Returns all asset metadata in stable identity order."]
    pub fn assets(&self) -> impl Iterator<Item = &AssetMetadata> {
        self.assets.values()
    }

    #[doc = " Returns all connection metadata in stable identity order."]
    pub fn connections(&self) -> impl Iterator<Item = &ConnectionMetadata> {
        self.connections.values()
    }
}

#[doc = r" Builds reporting metadata from a complete chart and caller-owned metadata."]
#[doc = r""]
#[doc = r" The returned value owns a snapshot of all chart labels and the supplied"]
#[doc = r" asset and connection metadata. Later changes to caller state therefore do"]
#[doc = r" not alter an in-progress report."]
#[doc = r""]
#[doc = r" # Errors"]
#[doc = r""]
#[doc = r" Returns the original [`MetadataError`] from account metadata or snapshot"]
#[doc = r" validation. Asset and connection metadata are otherwise passed through"]
#[doc = r" without reinterpretation."]
pub fn build_report_metadata(
    chart: &ChartOfAccounts,
    assets: Vec<AssetMetadata>,
    connections: Vec<ConnectionMetadata>,
) -> Result<ReportMetadata, MetadataError> {
    let accounts = chart
        .accounts()
        .map(|account| AccountMetadata::try_new(account.id(), account.label().as_str()))
        .collect::<Result<Vec<_>, _>>()?;
    ReportMetadata::try_new(accounts, assets, connections)
}


mod validation;
pub use validation::MetadataError;
use validation::validate_text;
