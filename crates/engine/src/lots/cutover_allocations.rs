#![doc = "Reads and edits cutover allocations through the storage owner, and attaches them to the saved policy changes they name."]

use std::collections::BTreeMap;

use clams_ledger::{AccountId, Amount, ConnectionId, DateTime, Utc};
use clams_lots::{
    CustodyAllocation, CustodyId, EventId, PolicyError, PolicySchedule, SelectionScope,
};
use clams_reports::{ReportIssue, ReportIssueKind};
use clams_storage_sqlite::api::StorageError;
use clams_storage_sqlite::api::cutover_allocations::CutoverAllocation;

use super::LotsError;
use crate::{Engine, EngineRead};

impl EngineRead<'_> {
    #[doc = "Every saved cutover allocation, ordered by policy change instant, custody and position."]
    #[doc = "# Errors"]
    #[doc = "Returns invalid stored allocations or storage failures."]
    pub fn cutover_allocations(&self) -> Result<Vec<CutoverAllocation>, StorageError> {
        self.view().cutover_allocations()
    }

    #[doc = "Rejects an allocation whose custody is not an owned account of a registered connection, or"]
    #[doc = "whose instant is not a saved gains policy change from pool scope to custody scope."]
    fn check_allocation(&self, allocation: &CutoverAllocation) -> Result<(), StorageError> {
        let reject = |reason: String| Err(StorageError::InvalidInput(reason));
        let custody = &allocation.custody_id;
        let Some((connection, account)) = custody.split_once(':') else {
            return reject(format!(
                "custody {custody} must be CONNECTION_ID:ACCOUNT_ID of an owned Bitcoin account"
            ));
        };
        let unknown = |detail: &str| {
            reject(format!(
                "custody {custody} names no registered connection and owned account ({detail}); use CONNECTION_ID:ACCOUNT_ID from connection list and chart account list"
            ))
        };
        let connection = match connection.parse::<ConnectionId>() {
            Ok(id) => id,
            Err(error) => return unknown(&error.to_string()),
        };
        let account = match account.parse::<AccountId>() {
            Ok(id) => id,
            Err(error) => return unknown(&error.to_string()),
        };
        if self.connection_descriptor(connection)?.is_none() {
            return unknown("the connection is not registered");
        }
        if !crate::chart_edit::read_chart(self)?
            .owned_asset_accounts()
            .contains(&account)
        {
            return unknown("the account is not an owned asset account");
        }
        let at = allocation.effective_from;
        let changes_scope = self
            .settings()?
            .gains
            .is_some_and(|schedule| custody_changes(&schedule).any(|change| change == at));
        if !changes_scope {
            return reject(format!(
                "no saved gains policy changes from pool scope to custody scope at {at}; save one with settings set --gains-method METHOD --scope custody --effective-from {at}",
                at = at.to_rfc3339()
            ));
        }
        allocations(allocation)
            .map(drop)
            .map_err(|error| StorageError::InvalidInput(error.to_string()))
    }
}

impl Engine {
    #[doc = "Replaces one custody's allocation at one saved policy change and returns the replaced one."]
    #[doc = "Whether its lots are open and the custody holds them is checked when a report applies it."]
    #[doc = "# Errors"]
    #[doc = "Rejects an unknown custody, an instant that is no saved change from pool to custody scope,"]
    #[doc = "and malformed lots, and returns storage failures, all without durable changes."]
    pub fn set_cutover_allocation(
        &mut self,
        allocation: &CutoverAllocation,
        dry_run: bool,
    ) -> Result<Option<CutoverAllocation>, StorageError> {
        self.read()?.check_allocation(allocation)?;
        self.store.set_cutover_allocation(allocation, dry_run)
    }

    #[doc = "Removes one custody's allocation at one policy change and returns it, or absent when none was saved."]
    #[doc = "# Errors"]
    #[doc = "Returns storage failures without durable changes."]
    pub fn delete_cutover_allocation(
        &mut self,
        effective_from: DateTime<Utc>,
        custody_id: &str,
        dry_run: bool,
    ) -> Result<Option<CutoverAllocation>, StorageError> {
        self.store
            .delete_cutover_allocation(effective_from, custody_id, dry_run)
    }
}

#[doc = "The lot library's validated allocations of one saved custody allocation."]
fn allocations(allocation: &CutoverAllocation) -> Result<Vec<CustodyAllocation>, PolicyError> {
    let custody =
        CustodyId::try_new(&allocation.custody_id).map_err(PolicyError::InvalidLotIdentity)?;
    allocation
        .lots
        .iter()
        .map(|lot| {
            CustodyAllocation::try_new(
                custody.clone(),
                EventId::try_new(&lot.acquisition_lot_id)
                    .map_err(PolicyError::InvalidLotIdentity)?,
                Amount::from_msats(lot.quantity_msats),
            )
        })
        .collect()
}

#[doc = "Instants at which `schedule` changes from pool scope to custody scope, where allocations apply."]
fn custody_changes(schedule: &PolicySchedule) -> impl Iterator<Item = DateTime<Utc>> + '_ {
    schedule
        .policies()
        .zip(schedule.later())
        .filter(|(before, cutover)| {
            before.scope() == SelectionScope::Pool
                && cutover.policy().scope() == SelectionScope::Custody
        })
        .map(|(_, cutover)| cutover.at())
}

#[doc = "Saved allocations a schedule cannot apply: no saved policy changes from pool scope to custody"]
#[doc = "scope at their instant, since the policy settings changed after they were saved."]
#[derive(Default)]
pub(super) struct Unapplied(Vec<(DateTime<Utc>, String)>);

impl Unapplied {
    #[doc = "One review issue per unapplied allocation, keyed like the cutover issues of its instant."]
    #[doc = "# Errors"]
    #[doc = "Returns [`LotsError`] when an issue cannot be stated within the report bounds."]
    pub(super) fn issues(self) -> Result<Vec<ReportIssue>, LotsError> {
        self.0
            .into_iter()
            .map(|(at, custody)| {
                ReportIssue::try_new(
                    &format!("gains-policy-cutover:{}", at.to_rfc3339()),
                    ReportIssueKind::NeedsReview,
                    &format!(
                        "the allocation saved for custody {custody} applies at no saved change from pool scope to custody scope, so it was not applied; remove it with designation cutover remove or save the policy change again"
                    ),
                )
                .map_err(LotsError::from)
            })
            .collect()
    }
}

#[doc = "The schedule with each change from pool to custody scope carrying the saved allocations of"]
#[doc = "custodies `includes` accepts, in custody then position order, and those it cannot apply."]
#[doc = "# Errors"]
#[doc = "Returns [`PolicyError`] for a saved allocation the lot library rejects."]
pub(super) fn attach(
    schedule: &PolicySchedule,
    saved: &[CutoverAllocation],
    includes: impl Fn(&str) -> bool,
) -> Result<(PolicySchedule, Unapplied), PolicyError> {
    let changes: Vec<DateTime<Utc>> = custody_changes(schedule).collect();
    let mut by_instant: BTreeMap<DateTime<Utc>, Vec<CustodyAllocation>> = BTreeMap::new();
    let mut unapplied = Unapplied::default();
    for allocation in saved
        .iter()
        .filter(|allocation| includes(&allocation.custody_id))
    {
        if changes.contains(&allocation.effective_from) {
            by_instant
                .entry(allocation.effective_from)
                .or_default()
                .extend(allocations(allocation)?);
        } else {
            unapplied
                .0
                .push((allocation.effective_from, allocation.custody_id.clone()));
        }
    }
    let (first, later) = schedule.clone().into_parts();
    let later = later
        .into_iter()
        .map(|cutover| {
            let attached = by_instant.remove(&cutover.at()).unwrap_or_default();
            cutover.with_allocations(attached)
        })
        .collect();
    Ok((PolicySchedule::try_new(first, later)?, unapplied))
}
