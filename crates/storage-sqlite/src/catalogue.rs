#![doc = r" Account, asset and connection catalogue persistence and its integrity checks."]

use std::collections::{BTreeMap, BTreeSet};

use crate::api::catalogue::{
    AccountChildren, AccountCursor, AccountRecord, AssetCursor, AssetRecord, AssetReference,
    CatalogueChangeSet, CatalogueMutation, ConnectionConfigurationRecord,
    LightningNodeSourceNamespace, MAX_CATALOGUE_ACCOUNTS, NwcSourceNamespace, OnchainSourceCursor,
    OnchainSourceRecord, WatchedSources,
};
use crate::api::{ConnectionKind, Page, PageLimit, StorageError, next_revision};
use crate::codec::{account_blob, asset_blob, connection_blob, map_sql_error, onchain_source_blob};
use crate::write::{bump_chart_revision, bump_revision};
use crate::{SqliteReadView, SqliteStorage};
use clams_ledger::{AccountId, AssetId, ConnectionId, OnchainSourceId};
use clams_ledger::{Generation, Revision};
use rusqlite::{
    Connection, OptionalExtension, Transaction, TransactionBehavior, params, params_from_iter,
    types::Value,
};

#[doc = "SQL value marking a catalogue row deleted: the data revision committed by the deleting write."]
pub(crate) const DELETED_REVISION: &str =
    "(SELECT data_revision + 1 FROM root_state WHERE singleton = 1)";

const CONFIGURATION_ENVELOPE_VERSION: u32 = 1;

#[derive(serde::Deserialize, serde::Serialize)]
struct PersistedConfigurationEnvelope {
    version: u32,
    record: ConnectionConfigurationRecord,
}

pub(crate) fn invalid(message: impl Into<String>) -> StorageError {
    StorageError::InvalidInput(message.into())
}
pub(super) fn encode(value: &ConnectionConfigurationRecord) -> Result<Vec<u8>, StorageError> {
    serde_json::to_vec(&PersistedConfigurationEnvelope {
        version: CONFIGURATION_ENVELOPE_VERSION,
        record: value.clone(),
    })
    .map_err(|e| invalid(e.to_string()))
}
pub(super) fn decode(bytes: &[u8]) -> Result<ConnectionConfigurationRecord, StorageError> {
    let envelope: PersistedConfigurationEnvelope = crate::tolerant_json::from_slice(bytes)
        .map_err(|e| StorageError::Corruption(format!("catalogue record decoding failed: {e}")))?;
    if envelope.version != CONFIGURATION_ENVELOPE_VERSION {
        return Err(StorageError::UnsupportedFormat {
            component: "connection configuration",
            version: envelope.version,
        });
    }
    Ok(envelope.record)
}
fn read_json(
    db: &Connection,
    sql: &str,
    key: impl rusqlite::ToSql,
) -> Result<Option<ConnectionConfigurationRecord>, StorageError> {
    let bytes: Option<Vec<u8>> = db
        .query_row(sql, params![key], |r| r.get(0))
        .optional()
        .map_err(|e| map_sql_error("reading catalogue record", e))?;
    bytes.map(|v| decode(&v)).transpose()
}
#[doc = "Row filter selecting the live record with identity `?1`."]
const LIVE_ID: &str = "id=?1 AND deleted_revision IS NULL";
fn account(db: &Connection, id: AccountId) -> Result<Option<AccountRecord>, StorageError> {
    rows::ACCOUNTS.read_one(db, LIVE_ID, params![account_blob(id)])
}
fn asset(db: &Connection, id: AssetId) -> Result<Option<AssetRecord>, StorageError> {
    rows::ASSETS.read_one(db, LIVE_ID, params![asset_blob(id)])
}
pub(super) fn onchain_source(
    db: &Connection,
    id: OnchainSourceId,
) -> Result<Option<OnchainSourceRecord>, StorageError> {
    rows::ONCHAIN_SOURCES.read_one(db, LIVE_ID, params![onchain_source_blob(id)])
}
pub(crate) fn configuration(
    db: &Connection,
    id: ConnectionId,
) -> Result<Option<ConnectionConfigurationRecord>, StorageError> {
    let record: Option<ConnectionConfigurationRecord> = read_json(
        db,
        "SELECT record_json FROM catalogue_connection_configurations WHERE id=?1 AND deleted_revision IS NULL",
        connection_blob(id),
    )?;
    record
        .map(|record| {
            record.validate()?;
            validate_configuration_for_connection(&record, connection_kind(db, id)?, Ok(id))?;
            Ok(record)
        })
        .transpose()
}

fn validate_configuration_for_connection(
    record: &ConnectionConfigurationRecord,
    kind: ConnectionKind,
    requested_id: Result<ConnectionId, StorageError>,
) -> Result<(), StorageError> {
    record.configuration.validate_for_kind(kind)?;
    if record.configuration.connection_id != requested_id? {
        return Err(StorageError::Corruption(
            "connection configuration identity mismatch".into(),
        ));
    }
    Ok(())
}

fn validate_batch(count: usize, limit: PageLimit) -> Result<(), StorageError> {
    let row_limit = usize::try_from(limit.rows()).map_err(StorageError::invalid_because(
        "catalogue row limit is not representable",
    ))?;
    if count > row_limit {
        return Err(StorageError::LimitExceeded {
            resource: "catalogue batch keys",
            maximum: u64::from(limit.rows()),
            actual: u64::try_from(count).map_err(StorageError::invalid_because(
                "catalogue batch count is not representable",
            ))?,
        });
    }
    Ok(())
}

mod asset_usage;
mod batch_reads;
use batch_reads::{batch_json_connections, batch_records};
pub(crate) mod accounts;
mod read;
pub(crate) mod rows;
pub(crate) use accounts::initialize_accounts;
use accounts::{all_accounts, plan_accounts, validate_chart};
use rows::write_account;
pub(crate) use rows::write_asset;
mod ownership;
use ownership::connection_kind;
pub(crate) use ownership::write_configuration;
pub(crate) use ownership::{active_connection_identity, retained_connection_exists};
mod connection_cleanup;
mod integrity;
mod live_configurations;
mod mutations;
pub(crate) use mutations::stage_catalogue;
mod onchain;
mod policy_asset;
pub(crate) use policy_asset::register_policy_asset;
mod source_reservations;
use integrity::classification_changed;

pub(crate) use connection_cleanup::cleanup_connection_catalogue;

pub(crate) use integrity::integrity_issues;
pub(crate) use source_reservations::{
    claim_node_sources, claim_statement_archive, release_statement_archive, replace_watched,
};

mod historical;
