#![doc = r" Checks a write makes against every live connection configuration: label uniqueness and policy asset use."]

use super::{
    AssetReference, Connection, ConnectionConfigurationRecord, ConnectionId, StorageError, decode,
    map_sql_error,
};
use crate::api::catalogue::{ConnectionConfiguration, ConnectionSettings};

#[doc = r" Reads every live connection configuration; a deleted connection's configuration is retired."]
fn live_configurations(
    db: &Connection,
) -> Result<Vec<ConnectionConfigurationRecord>, StorageError> {
    let mut statement = db
        .prepare_cached(
            "SELECT record_json FROM catalogue_connection_configurations WHERE deleted_revision IS NULL ORDER BY id",
        )
        .map_err(|error| map_sql_error("preparing live connection configurations", error))?;
    let rows = statement
        .query_map([], |row| row.get::<_, Vec<u8>>(0))
        .map_err(|error| map_sql_error("reading live connection configurations", error))?;
    rows.map(|bytes| {
        decode(
            &bytes
                .map_err(|error| map_sql_error("reading live connection configurations", error))?,
        )
    })
    .collect()
}

#[doc = r" Rejects `configuration` when another live connection already holds its label."]
#[doc = r""]
#[doc = r" A deleted connection frees its label."]
#[doc = r""]
#[doc = r" # Errors"]
#[doc = r" Returns [`StorageError::ConnectionLabelTaken`] naming the holder, and adapter or"]
#[doc = r" corruption errors when the live configurations cannot be read."]
pub(super) fn require_label_free(
    db: &Connection,
    configuration: &ConnectionConfiguration,
) -> Result<(), StorageError> {
    let holder = live_configurations(db)?.into_iter().find(|other| {
        other.configuration.connection_id != configuration.connection_id
            && other.configuration.label == configuration.label
    });
    match holder {
        Some(holder) => Err(StorageError::ConnectionLabelTaken {
            label: configuration.label.clone(),
            holder: holder.configuration.connection_id,
        }),
        None => Ok(()),
    }
}

#[doc = r" The first live synced Liquid connection whose policy asset is one of `references`."]
#[doc = r""]
#[doc = r" An unsynced Liquid connection has no network yet, so it uses no policy asset."]
pub(super) fn liquid_policy_user(
    db: &Connection,
    references: &[&AssetReference],
) -> Result<Option<ConnectionId>, StorageError> {
    for record in live_configurations(db)? {
        let Some(ConnectionSettings::LiquidDescriptor(settings)) = &record.configuration.settings
        else {
            continue;
        };
        let id = record.configuration.connection_id;
        let Some(genesis) = crate::archive::stored_network(db, id)? else {
            continue;
        };
        let genesis: elements::BlockHash = genesis.parse().map_err(
            StorageError::corrupt_because("stored Liquid genesis block hash is malformed"),
        )?;
        if settings
            .policy_asset_reference(&genesis)
            .is_some_and(|reference| references.contains(&&reference))
        {
            return Ok(Some(id));
        }
    }
    Ok(None)
}
