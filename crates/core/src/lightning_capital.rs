#![doc = "Projects explicitly owned operating capital from published Lightning accounts and channel claims."]

use clams_chart::{AssetAccount, ChartOfAccounts, StandardAccount};
use clams_journal::lightning_policy::CapitalUse;
use clams_ledger::JournalGroup;
use clams_reports::lightning_profitability::ProfitScope;
use clams_reports::time_weighted::{BalanceChange, BalanceEvent};

#[doc = "Projects owned operating capital according to the selected policy."]
#[doc = "Only the selected node's effective Lightning assets and closing claims enter operating capital."]
#[must_use]
pub fn prepare_capital(
    journal: &JournalGroup,
    scope: ProfitScope,
    chart: &ChartOfAccounts,
    choice: Option<CapitalUse>,
) -> BalanceEvent {
    let changes = journal
        .postings()
        .iter()
        .filter(|posting| {
            choice != Some(CapitalUse::OutsideOperatingCapital)
                && posting.connection_id() == scope.node
                && posting.asset_id() == scope.bitcoin_asset
                && chart.path(posting.account_id()).is_some_and(|path| {
                    path.iter().any(|account| {
                        account.id() == StandardAccount::Asset(AssetAccount::Lightning).id()
                            || account.id()
                                == StandardAccount::Asset(AssetAccount::ChannelClaims).id()
                    })
                })
        })
        .map(|posting| BalanceChange {
            side: posting.side(),
            amount: posting.amount(),
        })
        .collect();
    BalanceEvent {
        timestamp: journal.timestamp(),
        changes,
    }
}
