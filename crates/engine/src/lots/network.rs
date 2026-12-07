#![doc = r" Selects a stable native-asset lot pool for one retained source network."]

use std::collections::{BTreeMap, BTreeSet};

use clams_ledger::{AssetId, ConnectionId, JournalGroup};
use clams_storage_sqlite::api::StorageError;
use clams_storage_sqlite::api::journal::JournalReadLimits;

use super::{LotsError, LotsRequest};
use crate::{EngineJournalRead, EngineRead, JournalReadError};

pub(super) struct NetworkSelection {
    pub(super) label: String,
    pub(super) connections: BTreeSet<ConnectionId>,
    pub(super) assets: BTreeSet<AssetId>,
    pub(super) asset: AssetId,
}

impl NetworkSelection {
    pub(super) fn contains(&self, journal: &JournalGroup) -> Result<bool, LotsError> {
        let mut included = false;
        let mut excluded = false;
        for posting in journal
            .postings()
            .iter()
            .filter(|posting| self.assets.contains(&posting.asset_id()))
        {
            if self.connections.contains(&posting.connection_id()) {
                included = true;
            } else {
                excluded = true;
            }
        }
        if included && excluded {
            return Err(StorageError::InvalidInput(
                "one Bitcoin journal spans distinct connection networks; reprocess its source contexts".to_owned(),
            ).into());
        }
        Ok(included)
    }

    #[doc = r" Whether a lot custody identity belongs to one of this network's connections."]
    pub(super) fn holds_custody(&self, custody: &str) -> bool {
        custody.split_once(':').is_some_and(|(connection, _)| {
            matches!(connection.parse::<ConnectionId>(), Ok(id) if self.connections.contains(&id))
        })
    }
}

#[doc = r" Selects the requested network's lot pool; a network without connections selects the empty native BTC pool."]
pub(super) fn select(
    read: &EngineRead<'_>,
    request: &LotsRequest,
) -> Result<NetworkSelection, LotsError> {
    require_assets(read, request)?;
    let groups = groups(read, request.read_limits)?;
    let label = match &request.network {
        Some(network) => network.clone(),
        None if groups.len() == 1 => groups
            .keys()
            .next()
            .cloned()
            .unwrap_or_else(|| clams_reports::UNSCOPED_NETWORK.to_owned()),
        None => {
            return Err(StorageError::InvalidInput(
                "multiple source networks are present; select a network for this lot fold"
                    .to_owned(),
            )
            .into());
        }
    };
    let connections = groups.get(&label).cloned().ok_or_else(|| {
        StorageError::InvalidInput(format!(
            "source network {label} is not present in this journal generation"
        ))
    })?;
    let assets = if connections.is_empty() {
        BTreeSet::from([request.bitcoin_asset])
    } else {
        native_assets(read, &connections, request.bitcoin_asset)?
    };
    let asset = assets.first().copied().ok_or_else(|| {
        StorageError::MissingDependency(format!(
            "native asset for {label}; register the configured Liquid policy asset"
        ))
    })?;
    Ok(NetworkSelection {
        label,
        connections,
        assets,
        asset,
    })
}

#[doc = "Reads each source connection's registered native lot asset without a reporting currency."]
fn native_assets(
    read: &EngineRead<'_>,
    connections: &BTreeSet<ConnectionId>,
    bitcoin: AssetId,
) -> Result<BTreeSet<AssetId>, StorageError> {
    let mut assets = BTreeSet::new();
    for connection in connections {
        let descriptor = read.connection_descriptor(*connection)?;
        let liquid = descriptor
            .and_then(|descriptor| descriptor.configuration)
            .and_then(|record| record.configuration.settings);
        if let Some(clams_storage_sqlite::api::catalogue::ConnectionSettings::LiquidDescriptor(
            settings,
        )) = liquid
        {
            let reference = read
                .view()
                .liquid_genesis(*connection)?
                .and_then(|genesis| settings.policy_asset_reference(&genesis));
            if let Some(reference) = reference
                && let Some(asset) = read.asset_by_reference(&reference)?
            {
                assets.insert(asset.definition.id);
            }
        } else {
            assets.insert(bitcoin);
        }
    }
    Ok(assets)
}

fn groups(
    read: &EngineRead<'_>,
    limits: JournalReadLimits,
) -> Result<BTreeMap<String, BTreeSet<ConnectionId>>, JournalReadError> {
    let connections = EngineJournalRead::open(read, limits)?.generation_connection_metadata()?;
    let mut groups: BTreeMap<String, BTreeSet<ConnectionId>> = BTreeMap::new();
    for connection in connections {
        groups
            .entry(
                connection
                    .network
                    .unwrap_or_else(|| clams_reports::UNSCOPED_NETWORK.to_owned()),
            )
            .or_default()
            .insert(connection.id);
    }
    if groups.is_empty() {
        groups.insert(clams_reports::UNSCOPED_NETWORK.to_owned(), BTreeSet::new());
    }
    Ok(groups)
}

impl EngineRead<'_> {
    #[doc = r" Returns separate source networks for native Bitcoin and Liquid lot pools."]
    #[doc = "Networks without a registered native asset are omitted; unknown network authority is unscoped."]
    #[doc = r" # Errors"]
    #[doc = "Returns stale generation, missing native Bitcoin identity, metadata bounds or retained source decoding errors."]
    pub fn report_networks(
        &self,
        limits: JournalReadLimits,
    ) -> Result<Vec<String>, JournalReadError> {
        let bitcoin = self.native_bitcoin_asset()?.ok_or_else(|| {
            StorageError::MissingDependency("registered native Bitcoin asset".to_owned())
        })?;
        let mut networks = Vec::new();
        for (label, connections) in groups(self, limits)? {
            if connections.is_empty() || !native_assets(self, &connections, bitcoin)?.is_empty() {
                networks.push(label);
            }
        }
        Ok(networks)
    }
}

fn require_assets(read: &EngineRead<'_>, request: &LotsRequest) -> Result<(), LotsError> {
    let bitcoin = read.asset(request.bitcoin_asset)?.ok_or_else(|| {
        StorageError::InvalidInput("lot reports require the registered BTC asset".to_owned())
    })?;
    if !bitcoin.definition.is_native_bitcoin() {
        return Err(StorageError::InvalidInput(
            "lot reports require native BTC in satoshis".to_owned(),
        )
        .into());
    }
    if let Some(basis) = read.asset(request.basis_asset)? {
        let definition = basis.definition;
        if !definition.is_reporting_fiat() || definition.code != request.fiat.as_str() {
            return Err(StorageError::InvalidInput(
                "lot report basis must be the selected fiat currency in currency units at precision 2 with native-fiat valuation".to_owned(),
            )
            .into());
        }
    } else {
        let pair = clams_rates::CurrencyPair::btc_to(request.fiat.clone());
        if read.rate_coverage(&pair)?.latest.is_none() {
            return Err(StorageError::InvalidInput(
                "lot reports require a registered fiat basis asset".to_owned(),
            )
            .into());
        }
    }
    Ok(())
}
