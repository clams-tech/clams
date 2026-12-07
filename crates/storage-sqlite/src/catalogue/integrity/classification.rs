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
            CatalogueMutation::DeleteAccount { id, .. } => {
                delete_account_requires_rebuild(db, *id)?
            }
            CatalogueMutation::DeleteAsset { .. } => true,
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

#[doc = "Retiring an account requires a journal rebuild only when it has child accounts, journal postings, or account adjustments."]
fn delete_account_requires_rebuild(
    db: &Connection,
    id: clams_ledger::AccountId,
) -> Result<bool, StorageError> {
    let blob = crate::codec::account_blob(id);
    for (label, sql) in [
        (
            "checking retired account children",
            "SELECT EXISTS(SELECT 1 FROM catalogue_accounts WHERE parent_id = ?1)",
        ),
        (
            "checking retired account adjustments",
            "SELECT EXISTS(SELECT 1 FROM journal_account_adjustments WHERE account_id = ?1)",
        ),
        (
            "checking retired account postings",
            "SELECT EXISTS(SELECT 1 FROM postings WHERE account_id = ?1)",
        ),
    ] {
        let used: bool = db
            .query_row(sql, rusqlite::params![blob], |row| row.get(0))
            .map_err(|error| crate::codec::map_sql_error(label, error))?;
        if used {
            return Ok(true);
        }
    }
    Ok(false)
}
