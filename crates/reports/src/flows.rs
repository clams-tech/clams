#![doc = "Pure directed fund-flow projection over external account movements, clearing legs and multi-connection transfers."]

mod pair;

use std::collections::BTreeMap;

use clams_chart::{AccountKind, ChartOfAccounts};
use clams_ledger::{AccountId, Amount, AmountError, AssetId, ConnectionId, Decimal, EntrySide};
use thiserror::Error;

#[doc = "How an internal transfer between owned connections was matched."]
#[non_exhaustive]
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum TransferMechanism {
    #[doc = "Direct multi-connection Bitcoin or Liquid transfer journal."]
    Onchain,
    #[doc = "Paired Lightning clearing journals sharing one payment hash unit."]
    Lightning,
    #[doc = "Paired statement or managed-balance clearing journals sharing one link key."]
    Linked,
    #[doc = "Active user-asserted transfer link."]
    UserLink,
}

impl TransferMechanism {
    #[doc = "Returns the stable lowercase wire name of this transfer mechanism."]
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Onchain => "onchain",
            Self::Lightning => "lightning",
            Self::Linked => "linked",
            Self::UserLink => "user_link",
        }
    }
}

#[doc = "Correlation identity grouping two or more clearing postings of one internal transfer."]
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum ClearingGroup {
    #[doc = "Lightning payment-hash unit key."]
    Lightning(Vec<u8>),
    #[doc = "Statement or managed-balance settlement link key."]
    Linked(Vec<u8>),
    #[doc = "User transfer link UUID bytes."]
    UserLink([u8; 16]),
}

impl ClearingGroup {
    pub(super) const fn mechanism(&self) -> TransferMechanism {
        match self {
            Self::Lightning(_) => TransferMechanism::Lightning,
            Self::Linked(_) => TransferMechanism::Linked,
            Self::UserLink(_) => TransferMechanism::UserLink,
        }
    }
}

#[doc = "Aggregated period movement on one effective account, connection, asset and side."]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FlowMovement {
    #[doc = "Effective chart account."]
    pub account_id: AccountId,
    #[doc = "Posting connection."]
    pub connection_id: ConnectionId,
    #[doc = "Posting asset."]
    pub asset_id: AssetId,
    #[doc = "Debit or credit side."]
    pub side: EntrySide,
    #[doc = "Positive summed native quantity."]
    pub amount: Amount,
}

#[doc = "One non-excluded clearing posting belonging to a correlated transfer group."]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ClearingLeg {
    #[doc = "Transfer correlation group."]
    pub group: ClearingGroup,
    #[doc = "Connection whose clearing account posted this leg."]
    pub connection_id: ConnectionId,
    #[doc = "Transferred asset."]
    pub asset_id: AssetId,
    #[doc = "Debit leaves the connection into clearing; credit enters the connection from clearing."]
    pub side: EntrySide,
    #[doc = "Positive principal amount."]
    pub amount: Amount,
}

#[doc = "One asset-account posting on a direct multi-connection transfer journal."]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DirectTransferPosting {
    #[doc = "Stable journal key grouping postings of one transaction."]
    pub journal_key: i64,
    #[doc = "Connection owning the asset posting."]
    pub connection_id: ConnectionId,
    #[doc = "Transferred asset."]
    pub asset_id: AssetId,
    #[doc = "Credit departs the wallet; debit arrives at the wallet."]
    pub side: EntrySide,
    #[doc = "Positive posted amount."]
    pub amount: Amount,
}

#[doc = "Net external inflow (source account to connection) or outflow (connection to destination account)."]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ExternalFlow {
    #[doc = "Income or expense chart account."]
    pub account_id: AccountId,
    #[doc = "Connection receiving the inflow or funding the outflow."]
    pub connection_id: ConnectionId,
    #[doc = "Asset transferred."]
    pub asset_id: AssetId,
    #[doc = "Positive net quantity over the period."]
    pub amount: Amount,
}

#[doc = "Aggregated directed internal transfer volume from one owned connection to another."]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct InternalTransferFlow {
    #[doc = "Origin connection."]
    pub from_connection_id: ConnectionId,
    #[doc = "Destination connection."]
    pub to_connection_id: ConnectionId,
    #[doc = "Asset transferred."]
    pub asset_id: AssetId,
    #[doc = "Matching mechanism."]
    pub mechanism: TransferMechanism,
    #[doc = "Number of matched transfer legs or transactions."]
    pub count: u64,
    #[doc = "Positive summed principal transferred."]
    pub amount: Amount,
}

#[doc = "Explicit clearing or multi-party internal movement that could not be paired unambiguously."]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct UnmatchedClearingFlow {
    #[doc = "Connection holding the unmatched leg."]
    pub connection_id: ConnectionId,
    #[doc = "Asset of the unmatched leg."]
    pub asset_id: AssetId,
    #[doc = "Side of the unmatched clearing posting (debit outbound, credit inbound)."]
    pub side: EntrySide,
    #[doc = "Matching mechanism that carried the leg."]
    pub mechanism: TransferMechanism,
    #[doc = "Number of unmatched legs aggregated."]
    pub count: u64,
    #[doc = "Positive summed unmatched quantity."]
    pub amount: Amount,
}

#[doc = "Exact directed external and internal fund flows for one network and period."]
#[non_exhaustive]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FlowsReport {
    #[doc = "Net external inflows into owned connections."]
    pub external_inflows: Vec<ExternalFlow>,
    #[doc = "Paired internal transfers between owned connections."]
    pub internal_transfers: Vec<InternalTransferFlow>,
    #[doc = "Net external outflows from owned connections."]
    pub external_outflows: Vec<ExternalFlow>,
    #[doc = "Unmatched or ambiguous clearing legs left explicit."]
    pub unmatched_clearing: Vec<UnmatchedClearingFlow>,
}

#[doc = "Failure while projecting fund flows."]
#[non_exhaustive]
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum FlowError {
    #[doc = "Exact decimal accumulation overflowed."]
    #[error("flow total overflowed exact decimal range")]
    Overflow,
    #[doc = "Flow quantity failed exact amount validation."]
    #[error(transparent)]
    Amount(#[from] AmountError),
}

#[doc = "Builds deterministic external inflows, pairwise internal transfers, external outflows and unmatched clearing totals."]
#[doc = ""]
#[doc = "# Errors"]
#[doc = "Returns [`FlowError`] if exact decimal accumulation overflows or produces an invalid precision."]
pub fn build_flows_report(
    chart: &ChartOfAccounts,
    movements: &[FlowMovement],
    clearing_legs: &[ClearingLeg],
    direct_postings: &[DirectTransferPosting],
) -> Result<FlowsReport, FlowError> {
    let (external_inflows, external_outflows) = build_external_flows(chart, movements)?;
    let (internal_transfers, unmatched_clearing) =
        pair::pair_internal_flows(clearing_legs, direct_postings)?;
    Ok(FlowsReport {
        external_inflows,
        internal_transfers,
        external_outflows,
        unmatched_clearing,
    })
}

#[derive(Default)]
pub(super) struct NetTotals {
    pub(super) debit: Decimal,
    pub(super) credit: Decimal,
    pub(super) precision: u8,
}

fn build_external_flows(
    chart: &ChartOfAccounts,
    movements: &[FlowMovement],
) -> Result<(Vec<ExternalFlow>, Vec<ExternalFlow>), FlowError> {
    let mut totals = BTreeMap::<(AccountId, ConnectionId, AssetId), NetTotals>::new();
    for item in movements {
        let Some(account) = chart.get(item.account_id) else {
            continue;
        };
        if !matches!(account.kind(), AccountKind::Income | AccountKind::Expense) {
            continue;
        }
        let entry = totals
            .entry((item.account_id, item.connection_id, item.asset_id))
            .or_default();
        entry.precision = entry.precision.max(item.amount.precision());
        match item.side {
            EntrySide::Debit => {
                entry.debit = entry
                    .debit
                    .checked_add(item.amount.value())
                    .ok_or(FlowError::Overflow)?;
            }
            EntrySide::Credit => {
                entry.credit = entry
                    .credit
                    .checked_add(item.amount.value())
                    .ok_or(FlowError::Overflow)?;
            }
        }
    }
    let mut inflows = Vec::new();
    let mut outflows = Vec::new();
    for ((account_id, connection_id, asset_id), net) in totals {
        if net.credit > net.debit {
            let diff = net
                .credit
                .checked_sub(net.debit)
                .ok_or(FlowError::Overflow)?;
            inflows.push(ExternalFlow {
                account_id,
                connection_id,
                asset_id,
                amount: Amount::new(diff, net.precision)?,
            });
        } else if net.debit > net.credit {
            let diff = net
                .debit
                .checked_sub(net.credit)
                .ok_or(FlowError::Overflow)?;
            outflows.push(ExternalFlow {
                account_id,
                connection_id,
                asset_id,
                amount: Amount::new(diff, net.precision)?,
            });
        }
    }
    sort_external(&mut inflows);
    sort_external(&mut outflows);
    Ok((inflows, outflows))
}

fn sort_external(rows: &mut [ExternalFlow]) {
    rows.sort_by(|left, right| {
        right
            .amount
            .value()
            .cmp(&left.amount.value())
            .then_with(|| left.account_id.cmp(&right.account_id))
            .then_with(|| left.connection_id.cmp(&right.connection_id))
            .then_with(|| left.asset_id.cmp(&right.asset_id))
    });
}
