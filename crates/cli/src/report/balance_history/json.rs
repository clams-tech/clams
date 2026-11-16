#![doc = "JSON presentation of finalized samples and their accepted calendar provenance."]

use clams_engine::balance_history::{BalanceHistoryReceipt, BalanceHistoryRequest};
use clams_reports::{
    AssetMetadata,
    balance_history::{AccountSelection, BalanceHistorySample},
};
use serde_json::{Value, json};

use crate::{
    report::{account_json, bounded::bounded_render, catalogue, journal_coverage, origin_json},
    storage::CliResult,
};

pub(super) fn render(
    receipt: &BalanceHistoryReceipt,
    request: &BalanceHistoryRequest,
    assets: &[AssetMetadata],
) -> CliResult<String> {
    bounded_render(&json!({
        "schema": "clams.balance-history.v1",
        "selection": catalogue::selection_json(assets),
        "account_selection": match request.options.selection {
            AccountSelection::All => json!({"kind": "all"}),
            AccountSelection::Subtree(id) => json!({"kind": "subtree", "account_id": id.to_string()}),
        },
        "range": {"from": request.from.to_rfc3339(), "to": request.to.to_rfc3339(), "endpoints_inclusive": true},
        "interval": request.interval.as_str(),
        "timezone": crate::report::history::timezone_text(request.timezone),
        "networks": receipt.networks.iter().map(|network| json!({
            "network": network.network,
            "samples": network.samples.iter().map(sample).collect::<Vec<_>>(),
        })).collect::<Vec<_>>(),
        "provenance": {"generation": receipt.generation, "root_revision": receipt.root_revision, "scanned_journals": receipt.scanned_journals, "excluded_journals": receipt.excluded_journals, "issue_evidence_complete": receipt.issue_evidence_complete},
        "issues": crate::report::issues_json(&receipt.issues)?,
    })).map_err(crate::failure::context("balance history output is too large or could not be encoded; reduce the range, use a coarser interval or select an account subtree"))
}

fn sample(sample: &BalanceHistorySample) -> Value {
    json!({
        "as_of": sample.as_of().to_rfc3339(),
        "status": sample.status().as_str(),
        "coverage": journal_coverage(sample.coverage()),
        "origin": origin_json(sample.origin()),
        "views_overlap": true,
        "accounts": sample.accounts().iter().map(account_json).collect::<Vec<_>>(),
        "closing_accounts": sample.closing_accounts().map(|accounts| accounts.iter().map(account_json).collect::<Vec<_>>()),
    })
}
