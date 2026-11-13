#![doc = r" Preview and application of catalogue change sets."]

use super::{
    CatalogueChangeSet, CatalogueMutation, DELETED_AT, Revision, SqliteStorage, StorageError,
    Transaction, TransactionBehavior, bump_chart_revision, bump_revision, classification_changed,
    map_sql_error, params, plan_accounts, write_account,
};

mod assets;
mod configuration;
mod metadata_ownership;

impl SqliteStorage {
    #[doc = r" Applies every mutation in one transaction and returns the new root revision."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" Returns validation errors for invalid definitions, absent delete targets, an asset deletion while anything still uses the asset ([`StorageError::AssetInUse`]), ownership or hierarchy conflicts, and adapter errors if the atomic mutation fails."]
    pub fn apply_catalogue(
        &mut self,
        changes: &CatalogueChangeSet,
    ) -> Result<Revision, StorageError> {
        changes.validate()?;
        let tx = self
            .connection
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(|e| map_sql_error("starting catalogue changes", e))?;
        let revision = stage_catalogue(&tx, changes)?;
        tx.commit()
            .map_err(|e| map_sql_error("committing catalogue changes", e))?;
        Ok(revision)
    }

    #[doc = r" Runs every check and write of `apply_catalogue` in one transaction, then discards it."]
    #[doc = r""]
    #[doc = r" The result is what `apply_catalogue` would return for the same change set at the"]
    #[doc = r" moment of the call: the next root revision, or the same error. Nothing is persisted,"]
    #[doc = r" including queued invalidations."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" Returns the errors `apply_catalogue` would return, and adapter errors if the discarded transaction cannot be opened or rolled back."]
    pub fn preview_catalogue(
        &mut self,
        changes: &CatalogueChangeSet,
    ) -> Result<Revision, StorageError> {
        changes.validate()?;
        let tx = self
            .connection
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(|e| map_sql_error("starting catalogue preview", e))?;
        let revision = stage_catalogue(&tx, changes)?;
        tx.rollback()
            .map_err(|e| map_sql_error("discarding catalogue preview", e))?;
        Ok(revision)
    }
}

pub(crate) fn stage_catalogue(
    tx: &Transaction<'_>,
    changes: &CatalogueChangeSet,
) -> Result<Revision, StorageError> {
    let classification_changed = classification_changed(tx, &changes.changes)?;
    if let Some(records) = plan_accounts(tx, &changes.changes)? {
        mark_deleted_accounts(tx, &changes.changes)?;
        tx.execute(
            "DELETE FROM catalogue_accounts WHERE deleted_at IS NULL",
            [],
        )
        .map_err(|e| map_sql_error("replacing validated chart", e))?;
        for record in records.values() {
            write_account(tx, record)?;
        }
    }
    for change in &changes.changes {
        apply_change(tx, change)?;
    }
    assets::select_reporting_currency(tx, &changes.changes)?;
    if classification_changed {
        bump_chart_revision(tx)?;
    }
    bump_revision(tx)
}
pub(super) fn apply_change(
    tx: &Transaction<'_>,
    change: &CatalogueMutation,
) -> Result<(), StorageError> {
    match change {
        CatalogueMutation::SetReportingCurrency { .. }
        | CatalogueMutation::PutAccount { .. }
        | CatalogueMutation::UpdateAccount { .. }
        | CatalogueMutation::DeleteAccount { .. } => Ok(()),
        CatalogueMutation::PutAsset { definition } => assets::put(tx, definition),
        CatalogueMutation::DeleteAsset { id } => assets::delete(tx, *id),
        CatalogueMutation::PutOnchainSource { definition } => super::onchain::put(tx, definition),
        CatalogueMutation::DeleteOnchainSource { id } => super::onchain::delete(tx, *id),
        CatalogueMutation::PutConnectionConfiguration {
            configuration: definition,
        } => configuration::put(tx, definition, None),
        CatalogueMutation::PutWatchedConnectionConfiguration {
            configuration: definition,
            watched,
        } => configuration::put(tx, definition, Some(watched)),
        CatalogueMutation::PutMetadataOwnership { ownership: record } => {
            metadata_ownership::put(tx, record)
        }
    }
}

#[doc = "Marks each deleted account as deleted, keeping its last definition for historical reports."]
fn mark_deleted_accounts(
    tx: &Transaction<'_>,
    changes: &[CatalogueMutation],
) -> Result<(), StorageError> {
    for change in changes {
        if let CatalogueMutation::DeleteAccount { id, .. } = change {
            tx.execute(
                &format!(
                    "UPDATE catalogue_accounts SET deleted_at={DELETED_AT} WHERE id=?1 AND deleted_at IS NULL"
                ),
                params![id.to_string()],
            )
            .map_err(|e| map_sql_error("retaining deleted account metadata", e))?;
        }
    }
    Ok(())
}
