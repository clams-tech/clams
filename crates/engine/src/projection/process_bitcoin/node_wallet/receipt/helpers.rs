#![doc = "Helpers for node-wallet receipts: candidate selection and spend checks."]

mod candidate;
mod prepare;

pub(super) use candidate::{Candidate, select_candidate};
pub(super) use prepare::prepare_native_transaction;

use crate::projection::process_bitcoin::node_wallet::review_text;
use clams_core::{
    StandardRulesError,
    bitcoin::processing::{BitcoinSpendCheck, BitcoinSpendIssue, check_transaction_spends},
    build_standard_bitcoin_rules,
    transaction::PreparedTransactionEvidence,
};
use clams_journal::rules::AccountRules;
use clams_ledger::ConnectionId;

use crate::projection::bitcoin::BitcoinArchiveOptions;

pub(super) fn check_spends(
    prepared: &PreparedTransactionEvidence,
    transaction: &bitcoin::Transaction,
    options: &BitcoinArchiveOptions,
) -> Result<(), String> {
    let check = check_transaction_spends(
        transaction,
        prepared.scope.snapshot(),
        prepared.scope.network(),
        &prepared.spends,
        options.preparation.processing.bitcoin.spends(),
    )
    .map_err(|error| format!("transaction spend evidence is invalid: {error}"))?;
    match check {
        BitcoinSpendCheck::Clear => Ok(()),
        BitcoinSpendCheck::NeedsReview(issues)
            if !issues.is_empty()
                && issues.iter().all(|issue| {
                    matches!(issue, BitcoinSpendIssue::UnknownCompleteness { .. })
                }) =>
        {
            Ok(())
        }
        BitcoinSpendCheck::NeedsReview(issues) => Err(format!(
            "transaction has non-completeness spend issues: {}",
            review_text::spend_issues_text(&issues)
        )),
    }
}

pub(in crate::projection::process_bitcoin::node_wallet) fn receipt_rules(
    wallet: ConnectionId,
    options: &BitcoinArchiveOptions,
) -> Result<AccountRules, StandardRulesError> {
    build_standard_bitcoin_rules(
        &options.chart,
        &[wallet],
        options.user_rules.for_wallets(&[wallet]),
    )
}
