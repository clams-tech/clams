#![doc = "Compact paginated JSON presentation of finalized balance-history samples and hoisted chart metadata."]

use std::collections::BTreeMap;

use clams_engine::balance_history::{BalanceHistoryReceipt, BalanceHistoryRequest};
use clams_ledger::balances::JournalCoverage;
use clams_reports::{
    AssetMetadata,
    account_balances::{AccountAssetRow, AccountBalanceRow},
    balance_history::{AccountSelection, BalanceHistorySample},
};
use serde_json::{Map, Value, json};

use crate::{
    args::report::BalanceView,
    report::{
        account_connection_json, account_kind, bounded::bounded_render, catalogue,
        journal_coverage, normal_balance, origin_json, pagination::PageWindow, provenance,
        quantities_json,
    },
    storage::CliResult,
};

pub(super) fn render(
    read: &clams_engine::EngineRead<'_>,
    receipt: &BalanceHistoryReceipt,
    request: &BalanceHistoryRequest,
    assets: &[AssetMetadata],
    view: BalanceView,
    window: PageWindow,
    next: Option<&str>,
) -> CliResult<String> {
    let hoisted_accounts = collect_accounts(receipt, window);
    let next_command = next_action(receipt);
    bounded_render(&json!({
        "schema": "clams.balance-history.v1",
        "selection": catalogue::selection_json(assets),
        "accounts": hoisted_accounts,
        "account_selection": match request.options.selection {
            AccountSelection::Subtree(id) => json!({"kind": "subtree", "account_id": id.to_string()}),
            AccountSelection::All | _ => json!({"kind": "all"}),
        },
        "view": view.as_str(),
        "range": {"from": request.from.to_rfc3339(), "to": request.to.to_rfc3339(), "endpoints_inclusive": true},
        "interval": request.interval.as_str(),
        "timezone": request.timezone.to_string(),
        "networks": receipt.networks.iter().map(|network| {
            let sliced = window.slice(&network.samples);
            json!({
                "network": network.network,
                "total_samples": network.samples.len(),
                "samples": sliced.iter().map(|item| sample_json(item, view)).collect::<Vec<_>>(),
            })
        }).collect::<Vec<_>>(),
        "next": next,
        "next_command": next_command,
        "provenance": {"generation": receipt.generation, "root_revision": receipt.root_revision, "scanned_journals": receipt.scanned_journals, "excluded_journals": receipt.excluded_journals, "issue_evidence_complete": receipt.issue_evidence_complete},
        "issues": crate::report::issues_json(read, &receipt.issues)?,
    })).map_err(crate::failure::context("balance history output is too large or could not be encoded; reduce the range, use a coarser interval, pass a smaller --limit or select an account subtree"))
}

fn next_action(receipt: &BalanceHistoryReceipt) -> Option<&'static str> {
    if !receipt.issues.is_empty() {
        return Some("clams journals issues list");
    }
    if receipt.networks.iter().any(|network| {
        network
            .samples
            .iter()
            .any(|sample| sample.coverage() == JournalCoverage::Partial)
    }) {
        return Some("clams connection sync");
    }
    None
}

fn collect_accounts(receipt: &BalanceHistoryReceipt, window: PageWindow) -> Vec<Value> {
    let mut seen = BTreeMap::<String, Value>::new();
    for network in &receipt.networks {
        for sample in window.slice(&network.samples) {
            for row in sample.accounts() {
                insert_account_meta(&mut seen, row);
            }
        }
    }
    seen.into_values().collect()
}

fn insert_account_meta(seen: &mut BTreeMap<String, Value>, row: &AccountBalanceRow) {
    let account = row.account();
    let id = account.id().to_string();
    seen.entry(id.clone()).or_insert_with(|| {
        json!({
            "id": id,
            "key": account.key().as_str(),
            "label": account.label().as_str(),
            "kind": account_kind(account.kind()),
            "normal_balance": normal_balance(account.normal_balance()),
            "provenance": provenance(account.provenance()),
            "parent_id": account.parent_id().map(|parent| parent.to_string()),
        })
    });
}

fn sample_json(sample: &BalanceHistorySample, view: BalanceView) -> Value {
    json!({
        "as_of": sample.as_of().to_rfc3339(),
        "status": sample.status().as_str(),
        "coverage": journal_coverage(sample.coverage()),
        "origin": origin_json(sample.origin()),
        "views_overlap": view == BalanceView::Both,
        "closing_balances_available": sample.closing_accounts().is_some(),
        "accounts": compact_accounts(sample.accounts(), view),
    })
}

fn compact_accounts(rows: &[AccountBalanceRow], view: BalanceView) -> Vec<Value> {
    rows.iter()
        .filter(|row| !row.assets().is_empty())
        .map(|row| {
            let account = row.account();
            json!({
                "id": account.id().to_string(),
                "key": account.key().as_str(),
                "assets": row
                    .assets()
                    .iter()
                    .map(|asset| compact_asset(asset, view))
                    .collect::<Vec<_>>(),
            })
        })
        .collect()
}

fn compact_asset(row: &AccountAssetRow, view: BalanceView) -> Value {
    let mut map = Map::new();
    map.insert("asset_id".to_owned(), json!(row.asset().id().to_string()));
    map.insert("asset_code".to_owned(), json!(row.asset().code()));
    map.insert("views_overlap".to_owned(), json!(view == BalanceView::Both));
    if matches!(view, BalanceView::Both | BalanceView::Direct) {
        map.insert(
            "direct".to_owned(),
            row.direct().map_or(Value::Null, quantities_json),
        );
    }
    if matches!(view, BalanceView::Both | BalanceView::Subtree) {
        map.insert("subtree".to_owned(), quantities_json(row.subtree()));
    }
    if !row.connections().is_empty() {
        map.insert(
            "connection_rows_are_direct_alternatives".to_owned(),
            json!(true),
        );
        map.insert(
            "connections".to_owned(),
            json!(
                row.connections()
                    .iter()
                    .map(account_connection_json)
                    .collect::<Vec<_>>()
            ),
        );
    }
    Value::Object(map)
}
