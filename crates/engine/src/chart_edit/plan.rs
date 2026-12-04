#![doc = "Plans child account additions, metadata updates, protected retirements and unretirements."]

use clams_chart::{Account, ChartOfAccounts, DisplayLabel, Provenance, SemanticKey};
use clams_storage_sqlite::api::catalogue::{
    AccountChildren, AccountDefinition, AccountOrigin, AccountRecord, AccountUpdate,
    CatalogueMutation,
};

use super::{ChartEdit, ChartEditError, NewAccount};

fn parsed_label(label: &str) -> Result<DisplayLabel, ChartEditError> {
    DisplayLabel::new(label).map_err(ChartEditError::InvalidLabel)
}

fn planned_addition(
    chart: &ChartOfAccounts,
    new: &NewAccount,
) -> Result<CatalogueMutation, ChartEditError> {
    if chart.get(new.id).is_some() {
        return Err(ChartEditError::AccountExists(new.id));
    }
    let key = SemanticKey::new(&new.key).map_err(ChartEditError::InvalidKey)?;
    let label = parsed_label(&new.label)?;
    let parent = chart
        .get(new.parent_id)
        .ok_or(ChartEditError::UnknownAccount(new.parent_id))?;
    let kind = clams_storage_sqlite::api::catalogue::AccountKind::try_from(parent.kind())?;
    let normal_balance = new
        .normal_balance
        .unwrap_or_else(|| kind.conventional_normal_balance());
    let account = Account::new(
        new.id,
        key,
        label,
        parent.kind(),
        normal_balance.to_chart(),
        Provenance::Custom,
        Some(new.parent_id),
    );
    ChartOfAccounts::try_new(chart.accounts().cloned().chain(std::iter::once(account)))
        .map_err(ChartEditError::InvalidChart)?;
    Ok(CatalogueMutation::PutAccount {
        definition: AccountDefinition {
            id: new.id,
            key: new.key.clone(),
            label: new.label.clone(),
            description: new.description.clone(),
            kind,
            normal_balance,
            origin: AccountOrigin::Custom,
            parent_id: Some(new.parent_id),
            order: new.order,
        },
    })
}

fn planned_update(
    target: Option<&AccountRecord>,
    update: &AccountUpdate,
) -> Result<CatalogueMutation, ChartEditError> {
    target.ok_or(ChartEditError::UnknownAccount(update.id))?;
    if let Some(label) = &update.label {
        parsed_label(label)?;
    }
    Ok(CatalogueMutation::UpdateAccount {
        update: update.clone(),
    })
}

fn planned_retirement(
    chart: &ChartOfAccounts,
    target: Option<&AccountRecord>,
    id: clams_ledger::AccountId,
    children: AccountChildren,
) -> Result<CatalogueMutation, ChartEditError> {
    let record = target.ok_or(ChartEditError::UnknownAccount(id))?;
    if record.definition.parent_id.is_none() {
        return Err(ChartEditError::RootAccountRetained(id));
    }
    if record.definition.origin == AccountOrigin::System {
        return Err(ChartEditError::SystemAccountRetained(id));
    }
    if children == AccountChildren::Reject && chart.children_of(id).next().is_some() {
        return Err(ChartEditError::HasChildren(id));
    }
    Ok(CatalogueMutation::DeleteAccount { id, children })
}

fn planned_unretirement(
    chart: &ChartOfAccounts,
    retired: Option<&AccountRecord>,
    id: clams_ledger::AccountId,
) -> Result<CatalogueMutation, ChartEditError> {
    let Some(record) = retired else {
        return Err(if chart.get(id).is_some() {
            ChartEditError::NotRetired(id)
        } else {
            ChartEditError::UnknownAccount(id)
        });
    };
    let definition = &record.definition;
    let Some(parent) = definition.parent_id else {
        return Err(ChartEditError::NotCustom(id));
    };
    if definition.origin != AccountOrigin::Custom {
        return Err(ChartEditError::NotCustom(id));
    }
    if chart.get(parent).is_none() {
        return Err(ChartEditError::ParentRetired {
            account: id,
            parent,
        });
    }
    let account = definition.to_chart_account()?;
    ChartOfAccounts::try_new(chart.accounts().cloned().chain(std::iter::once(account)))
        .map_err(ChartEditError::InvalidChart)?;
    Ok(CatalogueMutation::PutAccount {
        definition: definition.clone(),
    })
}

#[doc = r" Decides one edit against the live chart and the stored target record."]
#[doc = r""]
#[doc = r" The target is the live record, or the retained retired record for an unretirement."]
#[doc = r" Pure: it validates names, ancestry, provenance and child policy before any write."]
#[doc = r" Sibling-label checks remain with the atomic storage commit."]
pub(super) fn plan(
    edit: &ChartEdit,
    chart: &ChartOfAccounts,
    target: Option<&AccountRecord>,
) -> Result<CatalogueMutation, ChartEditError> {
    match edit {
        ChartEdit::Add(new) => planned_addition(chart, new),
        ChartEdit::Update(update) => planned_update(target, update),
        ChartEdit::Retire { id, children } => planned_retirement(chart, target, *id, *children),
        ChartEdit::Unretire { id } => planned_unretirement(chart, target, *id),
    }
}
