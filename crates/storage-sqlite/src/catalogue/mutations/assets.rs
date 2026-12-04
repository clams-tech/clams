#![doc = r" Put and delete of asset definitions."]

use crate::api::StorageError;
use crate::api::catalogue::{AssetDefinition, AssetRecord, CatalogueMutation};
use rusqlite::{Transaction, params};

use super::super::{
    DELETED_REVISION, asset, asset_blob, invalid, map_sql_error, next_revision, write_asset,
};

pub(super) fn select_reporting_currency(
    tx: &Transaction<'_>,
    changes: &[CatalogueMutation],
) -> Result<(), StorageError> {
    let mut selected = None;
    for change in changes {
        if let CatalogueMutation::SetReportingCurrency { id } = change {
            selected = Some(*id);
        }
    }
    let current = crate::read_root(tx)?.reporting_currency;
    if let Some(id) = selected.or(current) {
        let record = asset(tx, id)?.ok_or_else(|| invalid("the reporting currency must remain a live asset; select another reporting currency with settings set --fiat CODE first"))?;
        if !record.definition.is_reporting_fiat() {
            return Err(invalid(
                "the reporting currency must use class fiat, currency units, precision 2 and native-fiat valuation and a three-letter uppercase currency code other than BTC; choose another currency with setup first",
            ));
        }
    }
    if let Some(id) = selected {
        tx.execute(
            "UPDATE root_state SET reporting_currency=?1 WHERE singleton=1",
            params![asset_blob(id)],
        )
        .map_err(|error| map_sql_error("selecting reporting currency", error))?;
    }
    Ok(())
}

pub(super) fn put(tx: &Transaction<'_>, definition: &AssetDefinition) -> Result<(), StorageError> {
    let current = asset(tx, definition.id)?;
    if current.as_ref().is_some_and(|record| {
        record.definition.unit != definition.unit
            || record.definition.precision != definition.precision
    }) && let Some(connection) = super::super::asset_usage::plugin_trade_user(tx, definition.id)?
    {
        return Err(StorageError::AssetInUse {
            code: definition.code.clone(),
            user: crate::api::catalogue::AssetUser::PluginTrade(connection),
        });
    }
    let revision = next_revision(current.map(|record| record.revision).unwrap_or_default())?;
    write_asset(
        tx,
        &AssetRecord {
            definition: definition.clone(),
            revision,
        },
    )
}

pub(super) fn delete(tx: &Transaction<'_>, id: clams_ledger::AssetId) -> Result<(), StorageError> {
    let record = asset(tx, id)?.ok_or_else(|| {
        invalid(format!(
            "asset {id} was not found; run asset list to find its UUID or exact code"
        ))
    })?;
    if let Some(user) = super::super::asset_usage::first_user(tx, &record)? {
        return Err(StorageError::AssetInUse {
            code: record.definition.code,
            user,
        });
    }
    tx.execute(
        "DELETE FROM catalogue_asset_references WHERE asset_id=?1",
        params![asset_blob(id)],
    )
    .map_err(|error| map_sql_error("releasing deleted asset references", error))?;
    tx.execute(
        &format!("UPDATE catalogue_assets SET deleted_revision={DELETED_REVISION} WHERE id=?1"),
        params![asset_blob(id)],
    )
    .map_err(|error| map_sql_error("deleting asset", error))?;
    Ok(())
}
