#![doc = r" Registration of a Liquid network's L-BTC at the connection's first sync."]

use super::rows::{ASSETS, asset_by_reference, write_asset};
use super::{StorageError, next_revision, params};
use crate::api::catalogue::{AssetDefinition, AssetRecord};
use rusqlite::Transaction;

#[doc = r" Registers `definition` unless an asset already holds its reference or its code."]
#[doc = r""]
#[doc = r" Returns the number of assets written: one, or zero when an existing asset is kept."]
#[doc = r""]
#[doc = r" # Errors"]
#[doc = r" Returns invalid input for a definition without a reference, and adapter errors."]
pub(crate) fn register_policy_asset(
    tx: &Transaction<'_>,
    definition: &AssetDefinition,
) -> Result<usize, StorageError> {
    let reference = definition.reference.as_ref().ok_or_else(|| {
        StorageError::InvalidInput("a Liquid policy asset must carry its token reference".into())
    })?;
    if asset_by_reference(tx, reference)?.is_some()
        || ASSETS
            .read_one(
                tx,
                "code=?1 AND deleted_revision IS NULL",
                params![definition.code],
            )?
            .is_some()
    {
        return Ok(0);
    }
    write_asset(
        tx,
        &AssetRecord {
            definition: definition.clone(),
            revision: next_revision(clams_ledger::Revision::default())?,
        },
    )?;
    Ok(1)
}
