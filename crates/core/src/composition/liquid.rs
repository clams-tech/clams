#![doc = "Standard rule set for Liquid wallets."]
use clams_chart::{
    AssetAccount, ChartOfAccounts, ExpenseAccount, IncomeAccount, LiabilityAccount,
    StandardAccount, validate_standard_accounts,
};
use clams_journal::rules::{LiquidDefaults, RuleConfig, WalletAccounts};
use clams_ledger::ConnectionId;

use super::validation::validate_config_references;
use super::{StandardRulesError, validate_wallet_count};

const STANDARD_LIQUID_ACCOUNTS: [StandardAccount; 7] = [
    StandardAccount::Asset(AssetAccount::Liquid),
    StandardAccount::Income(IncomeAccount::UncategorizedIncome),
    StandardAccount::Expense(ExpenseAccount::UncategorizedExpense),
    StandardAccount::Liability(LiabilityAccount::CounterpartyClearing),
    StandardAccount::Asset(AssetAccount::InternalTransferClearing),
    StandardAccount::Expense(ExpenseAccount::LiquidFees),
    StandardAccount::Expense(ExpenseAccount::BurnsAndLosses),
];

#[doc = r" Builds archivable standard account mappings for resolved Liquid activity."]
#[doc = r""]
#[doc = r" Wallets share the Liquid asset account, with connection and asset identities"]
#[doc = r" retained on each posting. Receipts and sends from or to an unknown counterparty"]
#[doc = r" use uncategorized income and expense; issuance uses counterparty clearing; fees"]
#[doc = r" and proven burns use their separate expense accounts. This"]
#[doc = r" configuration makes no income, asset-equivalence, ownership, chain, opening"]
#[doc = r" or completeness inference. Those facts remain inputs to the Liquid planner."]
#[doc = r""]
#[doc = r" The returned version-1 [`RuleConfig`] contains no user layer. Callers may"]
#[doc = r" combine it with explicit user rules through"]
#[doc = r" [`AccountRules::try_new`](clams_journal::rules::AccountRules::try_new), then"]
#[doc = r" validate those references against their chart. Peg principal uses the corresponding"]
#[doc = r" Bitcoin leg's ordinary counterparty mapping."]
#[doc = r""]
#[doc = r" # Errors"]
#[doc = r""]
#[doc = r" Returns [`StandardRulesError`] for excessive or duplicate wallets, invalid"]
#[doc = r" generated rules, missing or redefined standard accounts, or an account"]
#[doc = r" reference outside `chart`."]
pub fn build_standard_liquid_rules(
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
            managed_asset_account: None,
            liquid_asset_account: Some(StandardAccount::Asset(AssetAccount::Liquid).id()),
            channel_claim_account: None,
        })
        .collect::<Vec<_>>();
    let rules = RuleConfig::liquid_defaults(
        LiquidDefaults {
            receive_counterparty: StandardAccount::Income(IncomeAccount::UncategorizedIncome).id(),
            send_counterparty: StandardAccount::Expense(ExpenseAccount::UncategorizedExpense).id(),
            issuance_counterparty: StandardAccount::Liability(
                LiabilityAccount::CounterpartyClearing,
            )
            .id(),
            internal_transfer: StandardAccount::Asset(AssetAccount::InternalTransferClearing).id(),
            fee: StandardAccount::Expense(ExpenseAccount::LiquidFees).id(),
            burn: StandardAccount::Expense(ExpenseAccount::BurnsAndLosses).id(),
        },
        &wallet_accounts,
    )?;
    validate_standard_accounts(chart, &STANDARD_LIQUID_ACCOUNTS)?;
    validate_config_references(chart, &rules)?;
    Ok(rules)
}
