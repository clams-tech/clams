#![doc = r" The unit of source facts each journal belongs to, and the units the movements of a source change dirty."]

use bitcoin::{Txid, hashes::Hash as _, hex::FromHex as _};
use clams_ledger::{AssetId, ConnectionId};

use clams_journal::artifact::DirtyUnits;
use clams_journal::transfer::managed_balance::ManagedBalanceActivity;

use super::{
    UNIT_KIND_BITCOIN_TX, UNIT_KIND_LIGHTNING_RECORD, UNIT_KIND_LIQUID_TRANSACTION,
    UNIT_KIND_MANAGED_BALANCE,
};

#[doc = "Prefix of the managed-balance unit key of every side of one transfer: the link key follows."]
const MANAGED_LINK_PREFIX: &str = "link:";
#[doc = "Prefix of the managed-balance unit key of one activity without a transfer link."]
const MANAGED_ACTIVITY_PREFIX: &str = "activity:";

#[doc = "The managed-balance unit key of `activity`: `link:` and its transfer link key, shared by every side of the"]
#[doc = "transfer, or `activity:connection:provider id` for an activity without one."]
#[must_use]
pub fn managed_balance_unit(activity: &ManagedBalanceActivity) -> Vec<u8> {
    match activity.clearing() {
        Some((_, link_key)) => format!("{MANAGED_LINK_PREFIX}{link_key}").into_bytes(),
        None => format!(
            "{MANAGED_ACTIVITY_PREFIX}{}:{}",
            activity.connection(),
            activity.source_event_id()
        )
        .into_bytes(),
    }
}

const PLUGIN_EXCHANGE_PREFIX: &str = "exchange:";

#[doc = "The per-connection managed unit of a connector's exchange fills and BTC transfers."]
#[must_use]
pub fn plugin_exchange_unit(connection: ConnectionId) -> Vec<u8> {
    format!("{PLUGIN_EXCHANGE_PREFIX}{connection}").into_bytes()
}

#[doc = "The plugin connection whose exchange unit `unit` is; `None` for any other unit."]
#[must_use]
pub fn plugin_exchange_connection((kind, key): &(i64, Vec<u8>)) -> Option<ConnectionId> {
    if *kind != UNIT_KIND_MANAGED_BALANCE {
        return None;
    }
    let text = std::str::from_utf8(key.strip_prefix(PLUGIN_EXCHANGE_PREFIX.as_bytes())?);
    let Ok(Ok(connection)) = text.map(str::parse::<ConnectionId>) else {
        return None;
    };
    Some(connection)
}

#[doc = "The transfer link key a managed-balance unit key names; `None` for one activity's own unit."]
#[must_use]
pub fn managed_balance_link_key(unit_key: &[u8]) -> Option<String> {
    unit_key
        .strip_prefix(MANAGED_LINK_PREFIX.as_bytes())
        .map(|key| String::from_utf8_lossy(key).into_owned())
}

#[doc = "Unit kind of journals no rule assigns a unit; their unit key is the journal id."]
pub(crate) const UNIT_KIND_UNASSIGNED: i64 = 0;

const ONCHAIN_ENTITY_KIND: &str = "onchain-transaction";
const LIQUID_ENTITY_KIND: &str = "liquid-transaction";
const LIGHTNING_ID_PREFIX: &str = "lightning:";
const PHOENIXD_ENTITY_PREFIX: &str = "phoenixd:";

#[doc = "The unit of a journal that is not a statement event, from its origin kind, canonical entity and id."]
#[doc = ""]
#[doc = "An on-chain journal belongs to the transaction its id names (key: the displayed txid; a channel journal's"]
#[doc = "canonical entity may spell the id in the other byte order), a Liquid journal to its transaction, a Lightning journal to"]
#[doc = "its record (key: `connection:provider id`), and any other journal to itself."]
pub(crate) fn unit_of_journal(
    canonical_kind: &str,
    canonical_entity_id: &str,
    journal_id: &str,
) -> (i64, Vec<u8>) {
    let entity_txid = canonical_entity_id.rsplit(':').next().unwrap_or_default();
    if canonical_kind == ONCHAIN_ENTITY_KIND {
        let transaction = displayed_txid_in(journal_id).unwrap_or(entity_txid);
        return (UNIT_KIND_BITCOIN_TX, transaction.as_bytes().to_vec());
    }
    if canonical_kind == LIQUID_ENTITY_KIND {
        let transaction = displayed_txid_in(journal_id).unwrap_or(entity_txid);
        return (
            UNIT_KIND_LIQUID_TRANSACTION,
            transaction.as_bytes().to_vec(),
        );
    }
    if let Some(rest) = journal_id.strip_prefix(LIGHTNING_ID_PREFIX) {
        let mut fields = rest.splitn(3, ':');
        if let (Some(_network), Some(_kind), Some(record)) =
            (fields.next(), fields.next(), fields.next())
        {
            let key = if canonical_entity_id.starts_with(PHOENIXD_ENTITY_PREFIX)
                || canonical_entity_id.starts_with("nwc:")
            {
                record_with_raw_provider(record)
            } else {
                record.as_bytes().to_vec()
            };
            return (UNIT_KIND_LIGHTNING_RECORD, key);
        }
    }
    (UNIT_KIND_UNASSIGNED, journal_id.as_bytes().to_vec())
}

#[doc = "The record unit `connection:provider id` of a journal id record `connection:hex` whose provider id is spelled"]
#[doc = "in hex; the record as written when it is not that form."]
fn record_with_raw_provider(record: &str) -> Vec<u8> {
    let Some((connection, hex)) = record.split_once(':') else {
        return record.as_bytes().to_vec();
    };
    let Ok(provider) = Vec::<u8>::from_hex(hex) else {
        return record.as_bytes().to_vec();
    };
    let mut unit = connection.as_bytes().to_vec();
    unit.push(b':');
    unit.extend_from_slice(&provider);
    unit
}

#[doc = "The last field of a journal id that is a 64-digit lowercase hex transaction id; a Liquid network is named by"]
#[doc = "its 64-digit genesis hash ahead of it."]
fn displayed_txid_in(journal_id: &str) -> Option<&str> {
    journal_id.rsplit(':').find(|field| {
        field.len() == 64
            && field
                .bytes()
                .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
    })
}

#[doc = "The network an on-chain journal's canonical entity names, when the journal is an on-chain one."]
pub(crate) fn onchain_network(canonical_kind: &str, canonical_entity_id: &str) -> Option<String> {
    if canonical_kind != ONCHAIN_ENTITY_KIND {
        return None;
    }
    if let Some(rest) = canonical_entity_id.strip_prefix("tx:") {
        return rest.split_once(':').map(|(network, _)| network.to_owned());
    }
    let mut fields = canonical_entity_id.splitn(4, ':');
    fields.nth(2).map(str::to_owned)
}

#[doc = "The displayed form of a transaction id stored in internal byte order; empty for bytes that are no txid."]
fn displayed_txid(internal: &[u8]) -> Vec<u8> {
    if let Ok(bytes) = <[u8; 32]>::try_from(internal) {
        return Txid::from_byte_array(bytes).to_string().into_bytes();
    }
    Vec::new()
}

#[doc = "The units a change to one movement dirties: its own record, and the transaction of its origin and of each"]
#[doc = "transaction link key it exposes. `origin_is_transaction` marks an on-chain or Liquid transaction movement."]
#[must_use]
pub fn movement_units(
    connection: ConnectionId,
    origin_is_transaction: bool,
    origin_id: &[u8],
    transaction_keys: &[Vec<u8>],
) -> Vec<(i64, Vec<u8>)> {
    let mut units = Vec::new();
    if origin_is_transaction {
        push_transaction(&mut units, &displayed_txid(origin_id));
    } else {
        let mut record = connection.to_string().into_bytes();
        record.push(b':');
        record.extend_from_slice(origin_id);
        units.push((UNIT_KIND_LIGHTNING_RECORD, record));
    }
    for key in transaction_keys {
        push_transaction(&mut units, &displayed_txid(key));
    }
    units
}

fn push_transaction(units: &mut Vec<(i64, Vec<u8>)>, txid: &[u8]) {
    if txid.is_empty() {
        return;
    }
    units.push((UNIT_KIND_BITCOIN_TX, txid.to_vec()));
    units.push((UNIT_KIND_LIQUID_TRANSACTION, txid.to_vec()));
}

#[doc = "Stored Lightning partition prefix for a configured network and registered native asset."]
#[must_use]
pub fn lightning_partition(network: &str, asset: AssetId) -> String {
    format!("{}:{}{}", network.len(), network, asset)
}

#[doc = "Decodes the partition and settlement correlation of a retained Lightning hash issue."]
pub(crate) fn lightning_issue_key(key: &[u8]) -> Result<(), crate::api::StorageError> {
    let decode = || -> Result<(), String> {
        let text = std::str::from_utf8(key).map_err(|error| error.to_string())?;
        let (length, rest) = text.split_once(':').ok_or("partition length is missing")?;
        let length: usize = length.parse::<usize>().map_err(|error| error.to_string())?;
        let (network, rest) = rest
            .split_at_checked(length)
            .ok_or("partition network is truncated")?;
        network
            .parse::<bitcoin::Network>()
            .map_err(|error| error.to_string())?;
        let (asset, correlation) = rest
            .split_at_checked(36)
            .ok_or("partition asset is truncated")?;
        asset
            .parse::<AssetId>()
            .map_err(|error| error.to_string())?;
        correlation.parse::<clams_journal::lightning::SettlementCorrelation>()?;
        Ok(())
    };
    decode().map_err(|error| {
        crate::api::StorageError::Corruption(format!("invalid Lightning hash issue key: {error}"))
    })
}

#[doc = "The existing network and source-unit components of a Bitcoin issue identity."]
pub(crate) fn bitcoin_issue_unit(key: &[u8]) -> Option<(&str, &str)> {
    let Ok(text) = std::str::from_utf8(key) else {
        return None;
    };
    text.split_once(':')
}

#[doc = "Whether an issue of the unit `(unit_kind, unit_key)` is redone by a build that redoes `dirty`. Issues name their"]
#[doc = "unit differently from journals: an on-chain issue is keyed `network:txid`, so its network or its transaction"]
#[doc = "being dirty dirties it; a Liquid issue is keyed"]
#[doc = "by the 32 id bytes; a Lightning hash-group issue is redone when its own group unit (partition and correlation)"]
#[doc = "is among the dirty units, and a Lightning observation issue when the record unit of the observation is."]
pub(crate) fn issue_unit_is_dirty(dirty: &DirtyUnits, unit_kind: i64, unit_key: &[u8]) -> bool {
    if dirty.units.contains(&(unit_kind, unit_key.to_vec())) {
        return true;
    }
    match unit_kind {
        UNIT_KIND_BITCOIN_TX => {
            let Some((network, transaction)) = bitcoin_issue_unit(unit_key) else {
                return true;
            };
            dirty.networks.contains(network)
                || dirty
                    .units
                    .contains(&(UNIT_KIND_BITCOIN_TX, transaction.as_bytes().to_vec()))
        }
        UNIT_KIND_LIQUID_TRANSACTION => {
            let displayed = displayed_txid(unit_key);
            displayed.is_empty()
                || dirty
                    .units
                    .contains(&(UNIT_KIND_LIQUID_TRANSACTION, displayed))
        }
        UNIT_KIND_LIGHTNING_RECORD => record_unit_of_observation(unit_key)
            .is_none_or(|record| dirty.units.contains(&(UNIT_KIND_LIGHTNING_RECORD, record))),
        _ => false,
    }
}

#[doc = "The record unit (`connection:provider id`) of a Lightning observation id `connection:dataset:source id`, or"]
#[doc = "`connection:nwc:hex` and `connection:phoenixd:hex` for the transactions and payments whose provider id is"]
#[doc = "spelled in hex; `None` for an id of another form."]
pub(crate) fn record_unit_of_observation(observation: &[u8]) -> Option<Vec<u8>> {
    let mut fields = observation.splitn(3, |byte| *byte == b':');
    let (connection, family, source) = (fields.next()?, fields.next()?, fields.next()?);
    let provider = if matches!(family, b"nwc" | b"phoenixd") {
        let Ok(text) = std::str::from_utf8(source) else {
            return None;
        };
        let Ok(bytes) = Vec::<u8>::from_hex(text) else {
            return None;
        };
        bytes
    } else {
        source.to_vec()
    };
    let mut unit = connection.to_vec();
    unit.push(b':');
    unit.extend_from_slice(&provider);
    Some(unit)
}

