#![doc = "Compact paginated JSON presentation of finalized balance-history samples and hoisted chart metadata."]

use std::collections::BTreeMap;

use clams_chart::NormalBalance;
use clams_engine::balance_history::{BalanceHistoryReceipt, BalanceHistoryRequest};
use clams_ledger::{Timestamp, balances::JournalCoverage};
use clams_rates::FiatCode;
use clams_reports::{
    AssetMetadata,
    account_balances::{
        AccountAssetRow, AccountBalanceRow, AccountConnectionRow, BalanceQuantities,
    },
    balance_history::{AccountSelection, BalanceHistorySample},
};
use serde_json::{Map, Value, json};

use crate::{
    args::report::BalanceView,
    report::{
        account_connection_json, account_kind,
        bounded::bounded_render,
        catalogue,
        fiat::{FiatPricer, signed_net},
        journal_coverage, normal_balance, origin_json,
        pagination::PageWindow,
        provenance, quantities_json,
    },
    storage::CliResult,
};

pub(super) struct RenderRequest<'a> {
    pub read: &'a clams_engine::EngineRead<'a>,
    pub receipt: &'a BalanceHistoryReceipt,
    pub request: &'a BalanceHistoryRequest,
    pub assets: &'a [AssetMetadata],
    pub fiats: &'a [FiatCode],
    pub view: BalanceView,
    pub consolidate: bool,
    pub window: PageWindow,
    pub next: Option<&'a str>,
}

struct FiatCtx<'a> {
    read: &'a clams_engine::EngineRead<'a>,
    pricer: &'a mut FiatPricer,
    fiats: &'a [FiatCode],
    as_of: Timestamp,
}

pub(super) fn render(req: &RenderRequest<'_>) -> CliResult<String> {
    let hoisted_accounts = collect_accounts(req.receipt, req.window);
    let next_command = next_action(req.receipt);
    let mut pricer = FiatPricer::default();
    let mut networks = Vec::with_capacity(req.receipt.networks.len());
    for network in &req.receipt.networks {
        let sliced = req.window.slice(&network.samples);
        let mut samples = Vec::with_capacity(sliced.len());
        for item in sliced {
            let mut fctx = FiatCtx {
                read: req.read,
                pricer: &mut pricer,
                fiats: req.fiats,
                as_of: item.as_of(),
            };
            samples.push(sample_json(item, req.view, &mut fctx)?);
        }
        networks.push(json!({
            "network": network.network,
            "total_samples": network.samples.len(),
            "samples": samples,
        }));
    }
    let consolidated = if req.consolidate {
        Some(crate::report::consolidate::history::balance_history_json(
            req.read,
            req.receipt,
            req.fiats,
            req.window,
        )?)
    } else {
        None
    };
    let mut doc = json!({
        "schema": "clams.balance-history.v1",
        "selection": catalogue::selection_json(req.assets),
        "accounts": hoisted_accounts,
        "account_selection": match req.request.options.selection {
            AccountSelection::Subtree(id) => json!({"kind": "subtree", "account_id": id.to_string()}),
            AccountSelection::All | _ => json!({"kind": "all"}),
        },
        "view": req.view.as_str(),
        "range": {"from": req.request.from.to_rfc3339(), "to": req.request.to.to_rfc3339(), "endpoints_inclusive": true},
        "interval": req.request.interval.as_str(),
        "timezone": req.request.timezone.to_string(),
        "networks": networks,
        "next": req.next,
        "next_command": next_command,
        "provenance": {"generation": req.receipt.generation, "root_revision": req.receipt.root_revision, "scanned_journals": req.receipt.scanned_journals, "excluded_journals": req.receipt.excluded_journals, "issue_evidence_complete": req.receipt.issue_evidence_complete},
        "issues": crate::report::issues_json(req.read, &req.receipt.issues)?,
    });
    if let Some(tiers) = consolidated
        && let Some(obj) = doc.as_object_mut()
    {
        obj.insert("consolidated".to_owned(), Value::Array(tiers));
    }
    bounded_render(&doc).map_err(crate::failure::context("balance history output is too large or could not be encoded; reduce the range, use a coarser interval, pass a smaller --limit or select an account subtree"))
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

fn sample_json(
    sample: &BalanceHistorySample,
    view: BalanceView,
    fctx: &mut FiatCtx<'_>,
) -> CliResult<Value> {
    let totals = crate::report::consolidate::history::sample_totals_json(
        fctx.read,
        fctx.pricer,
        sample,
        fctx.fiats,
    )?;
    Ok(json!({
        "as_of": sample.as_of().to_rfc3339(),
        "status": sample.status().as_str(),
        "coverage": journal_coverage(sample.coverage()),
        "origin": origin_json(sample.origin()),
        "views_overlap": view == BalanceView::Both,
        "closing_balances_available": sample.closing_accounts().is_some(),
        "totals": totals,
        "accounts": compact_accounts(sample.accounts(), view, fctx)?,
    }))
}

fn compact_accounts(
    rows: &[AccountBalanceRow],
    view: BalanceView,
    fctx: &mut FiatCtx<'_>,
) -> CliResult<Vec<Value>> {
    let mut out = Vec::new();
    for row in rows {
        if row.assets().is_empty() {
            continue;
        }
        let account = row.account();
        let mut assets = Vec::with_capacity(row.assets().len());
        for asset in row.assets() {
            assets.push(compact_asset(asset, account.normal_balance(), view, fctx)?);
        }
        out.push(json!({
            "id": account.id().to_string(),
            "key": account.key().as_str(),
            "assets": assets,
        }));
    }
    Ok(out)
}

fn compact_asset(
    row: &AccountAssetRow,
    normal: NormalBalance,
    view: BalanceView,
    fctx: &mut FiatCtx<'_>,
) -> CliResult<Value> {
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
    if !fctx.fiats.is_empty() {
        let code = Some(row.asset().code());
        let qty = row.direct().unwrap_or_else(|| row.subtree());
        let valued = value_quantities(qty, normal, code, fctx)?;
        map.insert("fiat_valuations".to_owned(), Value::Object(valued));
    }
    if !row.connections().is_empty() {
        map.insert(
            "connection_rows_are_direct_alternatives".to_owned(),
            json!(true),
        );
        let mut connections = Vec::with_capacity(row.connections().len());
        for conn in row.connections() {
            connections.push(connection_with_fiat(
                conn,
                normal,
                row.asset().code(),
                fctx,
            )?);
        }
        map.insert("connections".to_owned(), Value::Array(connections));
    }
    Ok(Value::Object(map))
}

fn connection_with_fiat(
    row: &AccountConnectionRow,
    normal: NormalBalance,
    asset_code: &str,
    fctx: &mut FiatCtx<'_>,
) -> CliResult<Value> {
    let mut val = account_connection_json(row);
    if !fctx.fiats.is_empty()
        && let Some(obj) = val.as_object_mut()
    {
        let valued = value_quantities(row.quantities(), normal, Some(asset_code), fctx)?;
        obj.insert("fiat_valuations".to_owned(), Value::Object(valued));
    }
    Ok(val)
}

fn value_quantities(
    quantities: BalanceQuantities,
    normal: NormalBalance,
    asset_code: Option<&str>,
    fctx: &mut FiatCtx<'_>,
) -> CliResult<Map<String, Value>> {
    let signed = signed_net(quantities.observed_net(), normal)?;
    fctx.pricer.value_items(
        fctx.read,
        fctx.fiats,
        fctx.as_of,
        &[(asset_code, signed)],
        None,
    )
}
