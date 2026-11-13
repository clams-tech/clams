#![doc = "Validation that rule configurations reference only known accounts."]
use super::AccountReferenceError;
use clams_chart::ChartOfAccounts;
use clams_journal::rules::{AccountRules, RuleConfig};

#[doc = r" Validates that every account referenced by both layers of `rules` exists."]
#[doc = r""]
#[doc = r" Validation is deterministic: when several references are absent, the error"]
#[doc = r" identifies the missing account with the lowest [`clams_ledger::AccountId`]. Account kind"]
#[doc = r" and posting-role policy remain independent concerns."]
#[doc = r""]
#[doc = r" # Errors"]
#[doc = r""]
#[doc = r" Returns [`AccountReferenceError`] for the first missing account."]
pub fn validate_account_references(
    chart: &ChartOfAccounts,
    rules: &AccountRules,
) -> Result<(), AccountReferenceError> {
    validate_references(chart, rules.referenced_accounts())
}

pub(super) fn validate_config_references(
    chart: &ChartOfAccounts,
    rules: &RuleConfig,
) -> Result<(), AccountReferenceError> {
    validate_references(chart, rules.referenced_accounts())
}

fn validate_references(
    chart: &ChartOfAccounts,
    references: impl IntoIterator<Item = clams_ledger::AccountId>,
) -> Result<(), AccountReferenceError> {
    if let Some(account_id) = references
        .into_iter()
        .find(|&account_id| chart.get(account_id).is_none())
    {
        return Err(AccountReferenceError { account_id });
    }
    Ok(())
}
