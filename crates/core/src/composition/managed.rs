#![doc = "Standard rule set for managed trading wallets."]
use clams_chart::{
    AssetAccount, ChartOfAccounts, ExpenseAccount, IncomeAccount, StandardAccount,
    validate_standard_accounts,
};
use clams_journal::rules::{ManagedDefaults, RuleConfig, TradeDefaults, WalletAccounts};
use clams_ledger::ConnectionId;

use super::validation::validate_config_references;
use super::{StandardRulesError, validate_wallet_count};

const STANDARD_MANAGED_ACCOUNTS: [StandardAccount; 9] = [
    StandardAccount::Asset(AssetAccount::ManagedCustody),
    StandardAccount::Income(IncomeAccount::UncategorizedIncome),
    StandardAccount::Income(IncomeAccount::MiningIncome),
    StandardAccount::Income(IncomeAccount::InterestIncome),
    StandardAccount::Expense(ExpenseAccount::UncategorizedExpense),
    StandardAccount::Asset(AssetAccount::InternalTransferClearing),
    StandardAccount::Expense(ExpenseAccount::ManagedFees),
    StandardAccount::Asset(AssetAccount::TradeClearing),
    StandardAccount::Expense(ExpenseAccount::TradeFees),
];

#[doc = r" Builds complete standard managed-custody and trade rules."]
#[doc = r""]
#[doc = r" Each connection maps to the shared managed-custody asset account while its"]
#[doc = r" identity remains on the ledger posting. External receipts and sends use"]
#[doc = r" uncategorized income and expense, which the connection policy can replace."]
#[doc = r" Internal transfers use a technical clearing account. Trade"]
#[doc = r" legs balance independently through trade clearing. Managed service charges"]
#[doc = r" and trade charges retain distinct expense accounts."]
#[doc = r""]
#[doc = r" The returned [`RuleConfig`] contains no user layer and makes no ownership, rate or"]
#[doc = r" settlement inference. Callers establish account ownership and settlement in"]
#[doc = r" the separate statement policy before journalization."]
#[doc = r""]
#[doc = r" # Errors"]
#[doc = r""]
#[doc = r" Returns [`StandardRulesError`] for excessive or duplicate connections,"]
#[doc = r" invalid generated rules, missing or redefined standard accounts, or a final"]
#[doc = r" account reference outside `chart`."]
pub fn build_standard_managed_trade_rules(
    chart: &ChartOfAccounts,
    wallets: &[ConnectionId],
) -> Result<RuleConfig, StandardRulesError> {
    validate_wallet_count(wallets.len())?;
    let wallet_accounts = wallets
        .iter()
        .copied()
        .map(|wallet| WalletAccounts {
            wallet,
            wallet_asset_account: None,
            lightning_asset_account: None,
            managed_asset_account: Some(StandardAccount::Asset(AssetAccount::ManagedCustody).id()),
            liquid_asset_account: None,
            channel_claim_account: None,
        })
        .collect::<Vec<_>>();
    let managed = RuleConfig::managed_defaults(
        ManagedDefaults {
            receive_counterparty: StandardAccount::Income(IncomeAccount::UncategorizedIncome).id(),
            send_counterparty: StandardAccount::Expense(ExpenseAccount::UncategorizedExpense).id(),
            mining_income: StandardAccount::Income(IncomeAccount::MiningIncome).id(),
            interest_income: StandardAccount::Income(IncomeAccount::InterestIncome).id(),
            internal_transfer: StandardAccount::Asset(AssetAccount::InternalTransferClearing).id(),
            fee: StandardAccount::Expense(ExpenseAccount::ManagedFees).id(),
        },
        &wallet_accounts,
    )?;
    let trade = RuleConfig::trade_defaults(TradeDefaults {
        trade_clearing: StandardAccount::Asset(AssetAccount::TradeClearing).id(),
        fee: StandardAccount::Expense(ExpenseAccount::TradeFees).id(),
    })?;
    let rules = RuleConfig::combine(&[managed, trade])?;

    validate_standard_accounts(chart, &STANDARD_MANAGED_ACCOUNTS)?;
    validate_config_references(chart, &rules)?;
    Ok(rules)
}
