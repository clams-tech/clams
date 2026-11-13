#![doc = "Classifies published Lightning journals using effective accounts and explicit fee choices."]

use clams_chart::{ChartOfAccounts, ExpenseAccount, IncomeAccount, StandardAccount};
use clams_journal::lightning_policy::FeeUse;
use clams_journal::{ActivityKind, ChannelActivityKind, LightningActivityKind};
use clams_ledger::{EntrySide, JournalGroup, Posting, PostingRole};
use clams_reports::lightning_profitability::{
    ProfitComponent, ProfitEvent, ProfitKind, ProfitScope,
};

#[doc = "Classifies a selected journal without cloning planner facts or binding a decision to a revision."]
#[doc = "Fee choices attribute complete dedicated fee lines; principal and clearing never become costs."]
#[must_use]
pub fn prepare_profitability(
    journal: &JournalGroup,
    activity: ActivityKind,
    scope: ProfitScope,
    chart: &ChartOfAccounts,
    choice: Option<FeeUse>,
) -> ProfitEvent {
    let components = journal
        .postings()
        .iter()
        .filter(|posting| posting.asset_id() == scope.bitcoin_asset)
        .map(|posting| {
            let kind = component(posting, activity, scope, chart, choice);
            ProfitComponent {
                kind,
                amount: posting.amount(),
            }
        })
        .collect();
    ProfitEvent {
        timestamp: journal.timestamp(),
        components,
    }
}

fn component(
    posting: &Posting,
    activity: ActivityKind,
    scope: ProfitScope,
    chart: &ChartOfAccounts,
    choice: Option<FeeUse>,
) -> ProfitKind {
    let path = chart.path(posting.account_id());
    if posting.role() == PostingRole::Fee
        && path.as_ref().is_some_and(|path| {
            path.iter()
                .any(|account| account.kind() == clams_chart::AccountKind::Expense)
        })
    {
        if posting.connection_id() != scope.node {
            return if matches!(
                activity,
                ActivityKind::Channel(kind) if lifecycle(kind)
            ) {
                ProfitKind::UnattributedLifecycleCost
            } else {
                ProfitKind::NoProfit
            };
        }
        if posting.side() != EntrySide::Debit {
            return ProfitKind::Unresolved;
        }
        let liquidity = StandardAccount::Expense(ExpenseAccount::LiquidityFees).id();
        return fee_kind(
            activity,
            path.iter()
                .flatten()
                .any(|account| account.id() == liquidity),
            choice,
        );
    }
    let income = StandardAccount::Income(IncomeAccount::RoutingIncome).id();
    if activity == ActivityKind::Lightning(LightningActivityKind::Forward)
        && posting.connection_id() == scope.node
        && posting.side() == EntrySide::Credit
        && path.iter().flatten().any(|account| account.id() == income)
    {
        ProfitKind::RoutingIncome
    } else {
        ProfitKind::NoProfit
    }
}

fn fee_kind(activity: ActivityKind, liquidity: bool, choice: Option<FeeUse>) -> ProfitKind {
    match choice {
        None => {
            if activity == ActivityKind::Lightning(LightningActivityKind::Rebalance) {
                ProfitKind::LiquidityCost
            } else if matches!(
                activity,
                ActivityKind::Channel(kind) if lifecycle(kind)
            ) {
                ProfitKind::LifecycleMiningCost
            } else if activity == ActivityKind::Lightning(LightningActivityKind::Send) {
                ProfitKind::OrdinaryPaymentFee
            } else {
                ProfitKind::OutOfScopeCost
            }
        }
        Some(FeeUse::Operating)
            if activity == ActivityKind::Channel(ChannelActivityKind::Rounding) =>
        {
            ProfitKind::Unresolved
        }
        Some(FeeUse::Operating) => {
            if matches!(activity, ActivityKind::Lightning(_)) || liquidity {
                ProfitKind::LiquidityCost
            } else {
                ProfitKind::LifecycleMiningCost
            }
        }
        Some(FeeUse::OrdinaryPayment)
            if activity == ActivityKind::Lightning(LightningActivityKind::Send) =>
        {
            ProfitKind::OrdinaryPaymentFee
        }
        Some(FeeUse::OrdinaryPayment) => ProfitKind::Unresolved,
        Some(FeeUse::OutOfScope) => ProfitKind::OutOfScopeCost,
    }
}

fn lifecycle(kind: ChannelActivityKind) -> bool {
    matches!(
        kind,
        ChannelActivityKind::Open
            | ChannelActivityKind::Close
            | ChannelActivityKind::HtlcResolution
            | ChannelActivityKind::Penalty
            | ChannelActivityKind::Splice
    )
}
