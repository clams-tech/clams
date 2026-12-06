#![doc = r" Classification of catalogue changes that require a rebuild."]

use super::super::{CatalogueMutation, Connection, StorageError, account, asset};

#[doc = "Whether any account or asset mutation changes a field that journals are built from. A label-only edit does not."]
pub(crate) fn classification_changed(
    db: &Connection,
    changes: &[CatalogueMutation],
) -> Result<bool, StorageError> {
    for change in changes {
        let requires_rebuild = match change {
            CatalogueMutation::PutAccount { definition, .. } => {
                account_requires_rebuild(db, definition)?
            }
            CatalogueMutation::PutAsset { definition, .. } => {
                asset_requires_rebuild(db, definition)?
            }
            CatalogueMutation::DeleteAccount { .. } | CatalogueMutation::DeleteAsset { .. } => true,
            CatalogueMutation::UpdateAccount { .. }
            | CatalogueMutation::SetReportingCurrency { .. }
            | CatalogueMutation::PutConnectionConfiguration { .. }
            | CatalogueMutation::PutWatchedConnectionConfiguration { .. }
            | CatalogueMutation::PutOnchainSource { .. }
            | CatalogueMutation::DeleteOnchainSource { .. } => false,
        };
        if requires_rebuild {
            return Ok(true);
        }
    }
    Ok(false)
}

#[doc = "Changing an existing account's classification fields requires a rebuild; adding a new account does not."]
fn account_requires_rebuild(
    db: &Connection,
    definition: &crate::api::catalogue::AccountDefinition,
) -> Result<bool, StorageError> {
    Ok(account(db, definition.id)?.is_some_and(|old| {
        old.definition.key != definition.key
            || old.definition.kind != definition.kind
            || old.definition.normal_balance != definition.normal_balance
            || old.definition.parent_id != definition.parent_id
    }))
}

#[doc = "Changing an existing asset's classification fields or adding a non-fiat asset requires a rebuild; adding a reporting fiat asset does not."]
fn asset_requires_rebuild(
    db: &Connection,
    definition: &crate::api::catalogue::AssetDefinition,
) -> Result<bool, StorageError> {
    match asset(db, definition.id)? {
        None => Ok(!definition.is_reporting_fiat()),
        Some(old) => Ok(old.definition.precision != definition.precision
            || old.definition.unit != definition.unit
            || old.definition.class != definition.class
            || old.definition.code != definition.code
            || old.definition.reference != definition.reference
            || old.definition.aliases != definition.aliases),
    }
}
