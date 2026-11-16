#![doc = "Per-leg facts of a managed-balance activity: the instrument, activity and account role each leg posts with."]

use std::collections::BTreeSet;

use clams_ledger::{EntrySide, Instrument, InstrumentKind};

use super::{
    ManagedAccountKind, ManagedBalanceActivity, ManagedBalanceError, ManagedBalanceIssue,
    ManagedBalanceLeg, ManagedLegTarget,
};
use crate::{AccountRole, ActivityKind, ManagedActivityKind, ManagedHolding};

const INTEREST: &str = "interest";

const fn instrument_kind(kind: ManagedAccountKind) -> InstrumentKind {
    match kind {
        ManagedAccountKind::Deposit => InstrumentKind::DepositAccount,
        ManagedAccountKind::Credit => InstrumentKind::CreditAccount,
    }
}

const fn other_kind(kind: ManagedAccountKind) -> ManagedAccountKind {
    match kind {
        ManagedAccountKind::Deposit => ManagedAccountKind::Credit,
        ManagedAccountKind::Credit => ManagedAccountKind::Deposit,
    }
}

#[doc = r" The instrument each leg posts on, or the account issues that keep the activity unposted."]
#[doc = r""]
#[doc = r" A managed-account leg posts on its account's instrument, which must be among `known`"]
#[doc = r" and not also known as the other kind. Every other leg posts on the instrument of the"]
#[doc = r" activity's first managed-account leg in leg order."]
pub(super) fn resolve(
    activity: &ManagedBalanceActivity,
    known: &BTreeSet<Instrument>,
) -> Result<Result<Vec<Instrument>, Vec<ManagedBalanceIssue>>, ManagedBalanceError> {
    let mut accounts = Vec::with_capacity(activity.legs().len());
    let mut issues = Vec::new();
    for leg in activity.legs() {
        let ManagedLegTarget::ManagedAccount { provider_key, kind } = &leg.target else {
            accounts.push(None);
            continue;
        };
        let key = provider_key.as_bytes();
        let instrument = Instrument::try_new(activity.connection(), instrument_kind(*kind), key)?;
        let other = Instrument::try_new(
            activity.connection(),
            instrument_kind(other_kind(*kind)),
            key,
        )?;
        if known.contains(&other) {
            issues.push(ManagedBalanceIssue::AccountKindConflict {
                provider_key: provider_key.clone(),
            });
        } else if !known.contains(&instrument) {
            issues.push(ManagedBalanceIssue::UnknownAccount {
                provider_key: provider_key.clone(),
                kind: *kind,
            });
        }
        accounts.push(Some(instrument));
    }
    if !issues.is_empty() {
        issues.sort();
        issues.dedup();
        return Ok(Err(issues));
    }
    let home = accounts
        .iter()
        .flatten()
        .next()
        .copied()
        .ok_or(ManagedBalanceError::MissingManagedAccount)?;
    Ok(Ok(accounts
        .into_iter()
        .map(|account| account.unwrap_or(home))
        .collect()))
}

#[doc = r" One issue for each unclassified leg of `activity`."]
pub(super) fn unclassified(activity: &ManagedBalanceActivity) -> Vec<ManagedBalanceIssue> {
    activity
        .legs()
        .iter()
        .filter_map(|leg| match &leg.target {
            ManagedLegTarget::Unclassified { source_kind, .. } => {
                Some(ManagedBalanceIssue::UnclassifiedLeg {
                    leg: leg.id.clone(),
                    source_kind: source_kind.clone(),
                })
            }
            ManagedLegTarget::ManagedAccount { .. }
            | ManagedLegTarget::Income { .. }
            | ManagedLegTarget::Expense { .. }
            | ManagedLegTarget::Fee { .. }
            | ManagedLegTarget::TransferClearing { .. } => None,
        })
        .collect()
}

const fn managed(kind: ManagedActivityKind) -> ActivityKind {
    ActivityKind::Managed(kind)
}

fn is_interest(category: Option<&String>) -> bool {
    category.is_some_and(|category| category == INTEREST)
}

#[doc = r" The activity of a counterparty leg: interest income, other income, or an expense."]
fn counterparty_activity(target: &ManagedLegTarget) -> Option<ManagedActivityKind> {
    match target {
        ManagedLegTarget::Income { category } if is_interest(category.as_ref()) => {
            Some(ManagedActivityKind::InterestPayout)
        }
        ManagedLegTarget::Income { .. }
        | ManagedLegTarget::Unclassified {
            increases_on: EntrySide::Credit,
            ..
        } => Some(ManagedActivityKind::Receive),
        ManagedLegTarget::Expense { .. }
        | ManagedLegTarget::Unclassified {
            increases_on: EntrySide::Debit,
            ..
        } => Some(ManagedActivityKind::Send),
        ManagedLegTarget::ManagedAccount { .. }
        | ManagedLegTarget::Fee { .. }
        | ManagedLegTarget::TransferClearing { .. } => None,
    }
}

#[doc = r" The journal's summary activity, which also selects rules for its account and fee legs."]
#[doc = r""]
#[doc = r" A transfer when a leg clears a transfer or every leg is a managed account; otherwise"]
#[doc = r" a send when any leg is an expense, then a receipt, then an interest payout, and a send"]
#[doc = r" for an activity of fees alone."]
pub(super) fn summary<'a>(
    legs: impl Iterator<Item = &'a ManagedBalanceLeg> + Clone,
) -> ActivityKind {
    let transfer = legs
        .clone()
        .any(|leg| matches!(leg.target, ManagedLegTarget::TransferClearing { .. }))
        || legs
            .clone()
            .all(|leg| matches!(leg.target, ManagedLegTarget::ManagedAccount { .. }));
    if transfer {
        return managed(ManagedActivityKind::Transfer);
    }
    let kinds = legs
        .filter_map(|leg| counterparty_activity(&leg.target))
        .collect::<BTreeSet<_>>();
    [
        ManagedActivityKind::Send,
        ManagedActivityKind::Receive,
        ManagedActivityKind::InterestPayout,
    ]
    .into_iter()
    .find(|kind| kinds.contains(kind))
    .map_or(managed(ManagedActivityKind::Send), managed)
}

#[doc = r" The activity and account role one leg posts with, given the journal's summary activity."]
pub(super) fn activity_and_role(
    leg: &ManagedBalanceLeg,
    summary: ActivityKind,
) -> (ActivityKind, AccountRole) {
    if let Some(kind) = counterparty_activity(&leg.target) {
        return (managed(kind), AccountRole::Counterparty);
    }
    match leg.target {
        ManagedLegTarget::ManagedAccount {
            kind: ManagedAccountKind::Deposit,
            ..
        } => (summary, AccountRole::Managed(ManagedHolding::Deposit)),
        ManagedLegTarget::ManagedAccount {
            kind: ManagedAccountKind::Credit,
            ..
        } => (summary, AccountRole::Managed(ManagedHolding::Credit)),
        ManagedLegTarget::TransferClearing { .. } => (
            managed(ManagedActivityKind::Transfer),
            AccountRole::InternalTransfer,
        ),
        ManagedLegTarget::Fee { .. }
        | ManagedLegTarget::Income { .. }
        | ManagedLegTarget::Expense { .. }
        | ManagedLegTarget::Unclassified { .. } => (summary, AccountRole::Fee),
    }
}
