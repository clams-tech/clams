#![doc = r" Live chart reads, account change planning and chart validation."]

use super::{
    AccountChildren, AccountId, AccountRecord, BTreeMap, BTreeSet, CatalogueMutation, Connection,
    MAX_CATALOGUE_ACCOUNTS, StorageError, Transaction, invalid, next_revision, params,
    rows::ACCOUNTS, write_account,
};
use crate::api::catalogue::{
    AccountDefinition, AccountDescriptionEdit, AccountUpdate, CatalogueChangeSet,
};

pub(crate) fn all_accounts(
    db: &Connection,
) -> Result<BTreeMap<AccountId, AccountRecord>, StorageError> {
    let records = ACCOUNTS
        .read_all(
            db,
            "deleted_revision IS NULL ORDER BY id LIMIT ?1",
            params![MAX_CATALOGUE_ACCOUNTS + 1],
        )?
        .into_iter()
        .map(|record| (record.definition.id, record))
        .collect::<BTreeMap<_, _>>();
    if records.len() > MAX_CATALOGUE_ACCOUNTS {
        return Err(invalid("application chart exceeds account limit"));
    }
    Ok(records)
}
pub(super) fn validate_chart(
    records: &BTreeMap<AccountId, AccountRecord>,
) -> Result<(), StorageError> {
    if records.len() > MAX_CATALOGUE_ACCOUNTS {
        return Err(invalid("application chart exceeds account limit"));
    }
    let mut labels = BTreeSet::new();
    for record in records.values() {
        if !labels.insert((record.definition.parent_id, &record.definition.label)) {
            return Err(StorageError::AccountLabelTaken {
                label: record.definition.label.clone(),
            });
        }
    }
    let accounts = records
        .values()
        .map(|r| r.definition.to_chart_account())
        .collect::<Result<Vec<_>, _>>()?;
    clams_chart::ChartOfAccounts::try_new(accounts).map_err(|e| invalid(e.to_string()))?;
    Ok(())
}
pub(super) fn plan_accounts(
    db: &Connection,
    changes: &[CatalogueMutation],
) -> Result<Option<BTreeMap<AccountId, AccountRecord>>, StorageError> {
    if !changes.iter().any(|c| {
        matches!(
            c,
            CatalogueMutation::PutAccount { .. }
                | CatalogueMutation::UpdateAccount { .. }
                | CatalogueMutation::DeleteAccount { .. }
        )
    }) {
        return Ok(None);
    }
    let mut records = all_accounts(db)?;

    for change in changes {
        if let CatalogueMutation::PutAccount { definition } = change {
            let stored = match records.get(&definition.id) {
                Some(live) => Some(live.revision),
                None => super::historical::retired_account(db, definition.id)?
                    .map(|retired| retired.revision),
            };
            let revision = next_revision(stored.unwrap_or_default())?;
            records.insert(
                definition.id,
                AccountRecord {
                    definition: definition.clone(),
                    revision,
                },
            );
        }
        if let CatalogueMutation::UpdateAccount { update } = change {
            update_account(&mut records, update)?;
        }
    }
    for change in changes {
        if let CatalogueMutation::DeleteAccount { id, children, .. } = change {
            let parent = records
                .get(id)
                .ok_or_else(|| invalid("account delete target absent"))?
                .definition
                .parent_id;
            for record in records
                .values_mut()
                .filter(|r| r.definition.parent_id == Some(*id))
            {
                if *children == AccountChildren::Reject {
                    return Err(invalid("account still has children"));
                }
                record.definition.parent_id = parent;
                record.revision = next_revision(record.revision)?;
            }
            records.remove(id);
        }
    }
    validate_chart(&records)?;
    Ok(Some(records))
}

fn update_account(
    records: &mut BTreeMap<AccountId, AccountRecord>,
    update: &AccountUpdate,
) -> Result<(), StorageError> {
    let record = records
        .get_mut(&update.id)
        .ok_or_else(|| invalid("account update target absent"))?;
    if let Some(label) = &update.label {
        record.definition.label.clone_from(label);
    }
    if let Some(description) = &update.description {
        record.definition.description = match description {
            AccountDescriptionEdit::Set(value) => Some(value.clone()),
            AccountDescriptionEdit::Clear => None,
        };
    }
    record.revision = next_revision(record.revision)?;
    Ok(())
}

pub(crate) fn initialize_accounts(
    transaction: &Transaction<'_>,
    accounts: &[AccountDefinition],
) -> Result<(), StorageError> {
    if accounts.is_empty() {
        return Ok(());
    }
    let changes = CatalogueChangeSet {
        changes: accounts
            .iter()
            .cloned()
            .map(|definition| CatalogueMutation::PutAccount { definition })
            .collect(),
    };
    changes.validate()?;
    if let Some(records) = plan_accounts(transaction, &changes.changes)? {
        for record in records.values() {
            write_account(transaction, record)?;
        }
    }
    Ok(())
}
