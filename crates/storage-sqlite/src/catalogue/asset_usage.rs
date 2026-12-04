#![doc = r" Finds what still uses an asset inside the deleting transaction, so a used asset is never deleted."]

use clams_ledger::{AssetId, ConnectionId};
use rusqlite::{Connection, OptionalExtension as _, params};

use super::rows::ASSETS;
use super::{AssetRecord, StorageError};
use crate::api::catalogue::AssetUser;
use crate::codec::{asset_blob, decode_connection, map_sql_error};

#[doc = r" The first user of `record`: built-in Bitcoin, another asset's valuation, published postings or a"]
#[doc = r" live Liquid policy or a retained plugin trade."]
#[doc = r""]
#[doc = r" # Errors"]
#[doc = r" Returns adapter or corruption errors if the catalogue, postings or connections cannot be read."]
pub(super) fn first_user(
    db: &Connection,
    record: &AssetRecord,
) -> Result<Option<AssetUser>, StorageError> {
    let id = record.definition.id;
    if record.definition.is_native_bitcoin() {
        return Ok(Some(AssetUser::BuiltInBitcoin));
    }
    let dependent = ASSETS.read_one(
        db,
        "deleted_revision IS NULL AND valuation_asset=?1 AND id<>?1 ORDER BY code,id LIMIT 1",
        params![asset_blob(id)],
    )?;
    if let Some(dependent) = dependent {
        return Ok(Some(AssetUser::Valuation {
            code: dependent.definition.code,
        }));
    }
    let posted = db
        .query_row(
            "SELECT 1 FROM postings WHERE asset_id=?1 LIMIT 1",
            params![asset_blob(id).as_slice()],
            |row| row.get::<_, i64>(0),
        )
        .optional()
        .map_err(|error| map_sql_error("reading postings of an asset", error))?;
    if posted.is_some() {
        return Ok(Some(AssetUser::Postings));
    }
    if let Some(connection) = plugin_trade_user(db, id)? {
        return Ok(Some(AssetUser::PluginTrade(connection)));
    }
    let references = record
        .definition
        .reference
        .iter()
        .chain(&record.definition.aliases)
        .collect::<Vec<_>>();
    if references.is_empty() {
        return Ok(None);
    }
    Ok(
        super::live_configurations::liquid_policy_user(db, &references)?
            .map(AssetUser::LiquidConnection),
    )
}

#[doc = r" One connection whose retained exchange fills use the asset, even before publication."]
pub(super) fn plugin_trade_user(
    db: &Connection,
    id: AssetId,
) -> Result<Option<ConnectionId>, StorageError> {
    db.query_row(
        "SELECT connection_id FROM plugin_records WHERE trade_settled_at IS NOT NULL AND \
         (trade_sold_asset = ?1 OR trade_bought_asset = ?1 OR EXISTS(\
            SELECT 1 FROM plugin_trade_charges c \
            WHERE c.connection_id = plugin_records.connection_id \
              AND c.provider_id = plugin_records.provider_id \
              AND c.asset = ?1)) \
         ORDER BY connection_id LIMIT 1",
        [asset_blob(id)],
        |row| row.get::<_, Vec<u8>>(0),
    )
    .optional()
    .map_err(|error| map_sql_error("finding exchange fills that use the asset", error))?
    .map(|connection| decode_connection(&connection))
    .transpose()
}
