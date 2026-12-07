#![doc = "Applies a chart edit atomically as one change set, or previews it without writing."]

use clams_ledger::AccountId;
use clams_ledger::Revision;
use clams_storage_sqlite::api::catalogue::{AccountRecord, CatalogueChangeSet, CatalogueMutation};

use super::{ChartEdit, ChartEditError, ChartEditOutcome, plan::plan};
use crate::Engine;

use super::read_chart::read_chart;

fn names(text: Option<&str>, id: AccountId) -> bool {
    text.is_some_and(|text| matches!(text.parse::<AccountId>(), Ok(found) if found == id))
}

#[doc = r" Rejects retiring an account that any connection's unknown-counterparty policy names."]
fn retirement_unused_by_policies(
    read: &crate::EngineRead<'_>,
    id: AccountId,
) -> Result<(), ChartEditError> {
    for source in read.view().connection_sources()? {
        let connection = source.connection_id;
        if let Some(accounts) = crate::connection_policy::accounts::stored(read, connection)?
            && (names(accounts.receipts.as_deref(), id) || names(accounts.sends.as_deref(), id))
        {
            return Err(ChartEditError::AccountInPolicy {
                account: id,
                connection,
            });
        }
    }
    Ok(())
}

const fn target_id(edit: &ChartEdit) -> AccountId {
    match edit {
        ChartEdit::Add(new) => new.id,
        ChartEdit::Update(update) => update.id,
        ChartEdit::Retire { id, .. } | ChartEdit::Unretire { id } => *id,
    }
}

impl Engine {
    fn chart_edit_change_set(
        &self,
        edit: &ChartEdit,
    ) -> Result<CatalogueChangeSet, ChartEditError> {
        let read = self.read()?;
        let id = target_id(edit);
        let retired = read.view().retired_account(id)?;
        if matches!(edit, ChartEdit::Add(_)) && retired.is_some() {
            return Err(ChartEditError::AccountRetired(id));
        }
        let target = match edit {
            ChartEdit::Unretire { .. } => retired,
            ChartEdit::Add(_) | ChartEdit::Update(_) | ChartEdit::Retire { .. } => {
                read.account(id)?
            }
        };
        let chart = read_chart(&read)?;
        let mutation: CatalogueMutation = plan(edit, &chart, target.as_ref())?;
        if matches!(edit, ChartEdit::Retire { .. }) {
            retirement_unused_by_policies(&read, id)?;
        }
        Ok(CatalogueChangeSet {
            changes: vec![mutation],
        })
    }

    #[doc = r" Adds a child account, updates account metadata, or retires or unretires one custom account atomically."]
    #[doc = r""]
    #[doc = r" Planning rejects, with typed errors, invalid keys and labels, chart-invariant"]
    #[doc = r" violations, reuse of a live or retired identity, retiring a system account,"]
    #[doc = r" retiring an account with children unless they are moved, and retiring an account a"]
    #[doc = r" connection policy names for unknown-counterparty receipts or sends, and unretiring an"]
    #[doc = r" account that is live, not custom, or under a retired parent. The outcome states"]
    #[doc = r" whether the active journal generation became stale: if so, effective reports read"]
    #[doc = r" nothing until journals are reprocessed, and an account override targeting a retired"]
    #[doc = r" account must be cleared or rebound. Existing postings keep their account identities."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" Returns a [`ChartEditError`]; nothing is written on error."]
    pub fn edit_chart(&mut self, edit: &ChartEdit) -> Result<ChartEditOutcome, ChartEditError> {
        let changes = self.chart_edit_change_set(edit)?;
        let revision = self.apply_catalogue(&changes)?;
        let read = self.read()?;
        let account: Option<AccountRecord> = match edit {
            ChartEdit::Retire { .. } => read.view().retired_account(target_id(edit))?,
            ChartEdit::Add(_) | ChartEdit::Update(_) | ChartEdit::Unretire { .. } => {
                read.account(target_id(edit))?
            }
        };
        let journals_need_reprocessing = match read.active_generation()? {
            Some(active) => crate::projection::dirty::generation_is_stale(
                read.view(),
                &active,
                &read.root_info()?,
            )?,
            None => false,
        };
        Ok(ChartEditOutcome {
            revision,
            account,
            journals_need_reprocessing,
        })
    }

    #[doc = r" Validates a chart edit exactly as [`Self::edit_chart`] would, writing nothing."]
    #[doc = r""]
    #[doc = r" # Errors"]
    #[doc = r" Returns the errors `edit_chart` would return now."]
    pub fn preview_chart_edit(&mut self, edit: &ChartEdit) -> Result<Revision, ChartEditError> {
        let changes = self.chart_edit_change_set(edit)?;
        Ok(self.preview_catalogue(&changes)?)
    }
}
