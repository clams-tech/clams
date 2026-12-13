#![doc = "JSON formatting for balance-sheet reports, networks, accounts, totals and warnings."]

use clams_chart::NormalBalance;
use clams_engine::balance_sheet::{BalanceSheetReceipt, BalanceSheetWarning, NetworkBalanceSheet};
use clams_ledger::{
    EntrySide,
    balances::{BalanceOrigin, JournalCoverage, NetBalance},
};
use clams_rates::FiatCode;
use clams_reports::{
    AssetMetadata,
    account_balances::{
        AccountAssetRow, AccountBalanceRow, AccountConnectionRow, BalanceQuantities,
    },
    balance_sheet::BalanceSheetAssetTotals,
};
use serde_json::{Map, Value, json};

use super::fiat::{FiatPricer, signed_net};
use super::{
    account_kind, balance_status, catalogue, issues_json, journal_coverage, lots, normal_balance,
    provenance,
};
use crate::storage::CliResult;

pub(super) fn receipt(
    read: &clams_engine::EngineRead<'_>,
    receipt: &BalanceSheetReceipt,
    other_network_issues: &[clams_engine::api::JournalIssue],
    assets: &[AssetMetadata],
    fiats: &[FiatCode],
    from: Option<clams_ledger::Timestamp>,
) -> CliResult<Value> {
    let mut pricer = FiatPricer::default();
    let next_command = if !receipt.issues.is_empty() {
        Some("clams journals issues list")
    } else if receipt
        .networks
        .iter()
        .any(|network| network.report.account_balances().coverage() == JournalCoverage::Partial)
    {
        Some("clams connection sync")
    } else {
        None
    };
    let networks = receipt
        .networks
        .iter()
        .map(|network| network_json(read, &mut pricer, network, fiats))
        .collect::<CliResult<Vec<_>>>()?;
    let mut document = json!({
        "schema": "clams.balance-sheet.v1",
        "from": from.map(clams_ledger::Timestamp::to_rfc3339),
        "selection": catalogue::selection_json(assets),
        "networks": networks,
        "provenance": provenance_json(receipt),
        "issues": issues_json(read, &receipt.issues)?,
        "other_network_issues_count": other_network_issues.len(),
        "next_command": next_command,
    });
    if !other_network_issues.is_empty()
        && let Some(obj) = document.as_object_mut()
    {
        obj.insert(
            "other_network_issues".to_owned(),
            Value::Array(issues_json(read, other_network_issues)?),
        );
    }
    Ok(document)
}

fn network_json(
    read: &clams_engine::EngineRead<'_>,
    pricer: &mut FiatPricer,
    section: &NetworkBalanceSheet,
    fiats: &[FiatCode],
) -> CliResult<Value> {
    let report = &section.report;
    let balances = report.account_balances();
    let as_of = balances.as_of();
    let accounts = balances
        .accounts()
        .iter()
        .map(|row| account_json(read, pricer, as_of, row, fiats))
        .collect::<CliResult<Vec<_>>>()?;
    let totals = report
        .totals()
        .iter()
        .map(|total| total_json(read, pricer, as_of, total, fiats))
        .collect::<CliResult<Vec<_>>>()?;
    let mut map = Map::from_iter([
        ("network".to_owned(), json!(section.network)),
        (
            "included_networks".to_owned(),
            json!(section.included_networks),
        ),
        ("as_of".to_owned(), json!(as_of.to_rfc3339())),
        (
            "status".to_owned(),
            json!(balance_status(balances.status())),
        ),
        (
            "coverage".to_owned(),
            json!(journal_coverage(balances.coverage())),
        ),
        ("origin".to_owned(), origin_json(balances.origin())),
        ("views_overlap".to_owned(), json!(true)),
        ("accounts".to_owned(), Value::Array(accounts)),
        ("totals".to_owned(), Value::Array(totals)),
        (
            "warnings".to_owned(),
            json!(
                section
                    .warnings
                    .iter()
                    .map(warning_json)
                    .collect::<Vec<_>>()
            ),
        ),
        (
            "scan_scopes".to_owned(),
            json!(
                crate::connection::scan_scope::for_networks(read, &section.included_networks)?
                    .into_iter()
                    .map(|item| json!({
                        "connection_id": item.connection_id.to_string(),
                        "connection_label": item.label,
                        "bounded": item.bounded,
                        "summary": item.summary,
                        "scope": item.scope,
                    }))
                    .collect::<Vec<_>>()
            ),
        ),
    ]);
    if !fiats.is_empty() {
        map.insert(
            "fiat_valuations".to_owned(),
            Value::Object(network_fiat_valuations(
                read,
                pricer,
                as_of,
                report.totals(),
                fiats,
            )?),
        );
    }
    Ok(Value::Object(map))
}

pub(super) fn network_fiat_valuations(
    read: &clams_engine::EngineRead<'_>,
    pricer: &mut FiatPricer,
    as_of: clams_ledger::Timestamp,
    totals: &[BalanceSheetAssetTotals],
    fiats: &[FiatCode],
) -> CliResult<Map<String, Value>> {
    let pairs = |pick: fn(&BalanceSheetAssetTotals) -> NetBalance, normal: NormalBalance| {
        totals
            .iter()
            .map(|total| Ok((Some(total.asset().code()), signed_net(pick(total), normal)?)))
            .collect::<CliResult<Vec<_>>>()
    };
    let assets_items = pairs(BalanceSheetAssetTotals::assets, NormalBalance::Debit)?;
    let liabilities_items = pairs(BalanceSheetAssetTotals::liabilities, NormalBalance::Credit)?;
    let equity_items = pairs(BalanceSheetAssetTotals::equity, NormalBalance::Credit)?;
    let earnings_items = pairs(
        BalanceSheetAssetTotals::unclosed_earnings,
        NormalBalance::Credit,
    )?;
    let total_equity_items = pairs(BalanceSheetAssetTotals::total_equity, NormalBalance::Credit)?;
    let mut out = Map::new();
    for fiat in fiats {
        let single = std::slice::from_ref(fiat);
        let code = fiat.as_str();
        let entry = json!({
            "assets": pricer.value_items(read, single, as_of, &assets_items, None)?.remove(code),
            "liabilities": pricer.value_items(read, single, as_of, &liabilities_items, None)?.remove(code),
            "equity": pricer.value_items(read, single, as_of, &equity_items, None)?.remove(code),
            "unclosed_earnings": pricer.value_items(read, single, as_of, &earnings_items, None)?.remove(code),
            "total_equity": pricer.value_items(read, single, as_of, &total_equity_items, None)?.remove(code),
        });
        out.insert(code.to_owned(), entry);
    }
    Ok(out)
}

fn warning_json(warning: &BalanceSheetWarning) -> Value {
    json!({
        "kind": warning.kind.as_str(),
        "connection_id": warning.connection_id.map(|id| id.to_string()),
        "connection_label": warning.connection_label,
        "account_id": warning.account_id.map(|id| id.to_string()),
        "account_label": warning.account_label,
        "asset_id": warning.asset_id.map(|id| id.to_string()),
        "asset_code": warning.asset_code,
        "amount": warning.amount.map(lots::json::amount_json),
        "detail": warning.detail,
        "next_action": warning.next_action,
    })
}

fn account_json(
    read: &clams_engine::EngineRead<'_>,
    pricer: &mut FiatPricer,
    as_of: clams_ledger::Timestamp,
    row: &AccountBalanceRow,
    fiats: &[FiatCode],
) -> CliResult<Value> {
    let account = row.account();
    let mut map = Map::from_iter([
        ("id".to_owned(), json!(account.id().to_string())),
        ("key".to_owned(), json!(account.key().as_str())),
        ("label".to_owned(), json!(account.label().as_str())),
        ("kind".to_owned(), json!(account_kind(account.kind()))),
        (
            "normal_balance".to_owned(),
            json!(normal_balance(account.normal_balance())),
        ),
        (
            "provenance".to_owned(),
            json!(provenance(account.provenance())),
        ),
        (
            "parent_id".to_owned(),
            json!(account.parent_id().map(|id| id.to_string())),
        ),
        (
            "assets".to_owned(),
            json!(
                row.assets()
                    .iter()
                    .map(account_asset_json)
                    .collect::<Vec<_>>()
            ),
        ),
    ]);
    if !fiats.is_empty() && !row.assets().is_empty() {
        let normal = account.normal_balance();
        let items = row
            .assets()
            .iter()
            .map(|asset| {
                Ok((
                    Some(asset.asset().code()),
                    signed_net(asset.subtree().observed_net(), normal)?,
                ))
            })
            .collect::<CliResult<Vec<_>>>()?;
        map.insert(
            "fiat_valuations".to_owned(),
            Value::Object(pricer.value_items(read, fiats, as_of, &items, None)?),
        );
    }
    Ok(Value::Object(map))
}

fn account_asset_json(row: &AccountAssetRow) -> Value {
    json!({
        "asset": asset_json(row.asset()),
        "views_overlap": true,
        "connection_rows_are_direct_alternatives": true,
        "direct": row.direct().map(quantities_json),
        "subtree": quantities_json(row.subtree()),
        "connections": row.connections().iter().map(account_connection_json).collect::<Vec<_>>(),
    })
}

pub(super) fn account_connection_json(row: &AccountConnectionRow) -> Value {
    let connection = row.connection();
    let id = connection.id().to_string();
    let label = connection.label();
    let deleted = connection.is_deleted();
    let quantities = quantities_json(row.quantities());
    let instrument = row.instrument().map(|instrument| {
        json!({
            "kind": instrument.kind().as_str(),
            "id": instrument.reference(),
            "label": row.instrument_label(),
        })
    });
    json!({
        "id": id,
        "label": label,
        "deleted": deleted,
        "instrument": instrument,
        "quantities": quantities,
    })
}

fn total_json(
    read: &clams_engine::EngineRead<'_>,
    pricer: &mut FiatPricer,
    as_of: clams_ledger::Timestamp,
    total: &BalanceSheetAssetTotals,
    fiats: &[FiatCode],
) -> CliResult<Value> {
    let mut map = Map::from_iter([
        ("asset".to_owned(), asset_json(total.asset())),
        ("assets".to_owned(), net_json(total.assets())),
        ("liabilities".to_owned(), net_json(total.liabilities())),
        ("equity".to_owned(), net_json(total.equity())),
        (
            "unclosed_earnings".to_owned(),
            net_json(total.unclosed_earnings()),
        ),
        ("total_equity".to_owned(), net_json(total.total_equity())),
        (
            "total_liabilities_and_equity".to_owned(),
            net_json(total.total_liabilities_and_equity()),
        ),
        ("residual".to_owned(), net_json(total.residual())),
    ]);
    if !fiats.is_empty() {
        let code = Some(total.asset().code());
        let assets = [(code, signed_net(total.assets(), NormalBalance::Debit)?)];
        let liabilities = [(
            code,
            signed_net(total.liabilities(), NormalBalance::Credit)?,
        )];
        let total_equity = [(
            code,
            signed_net(total.total_equity(), NormalBalance::Credit)?,
        )];
        let mut valuations = Map::new();
        for fiat in fiats {
            let f = fiat.as_str();
            let single = std::slice::from_ref(fiat);
            valuations.insert(
                f.to_owned(),
                json!({
                    "assets": pricer.value_items(read, single, as_of, &assets, None)?.remove(f),
                    "liabilities": pricer.value_items(read, single, as_of, &liabilities, None)?.remove(f),
                    "total_equity": pricer.value_items(read, single, as_of, &total_equity, None)?.remove(f),
                }),
            );
        }
        map.insert("fiat_valuations".to_owned(), Value::Object(valuations));
    }
    Ok(Value::Object(map))
}

fn provenance_json(receipt: &BalanceSheetReceipt) -> Value {
    let stream = json!({
        "journals": receipt.stream.journals,
        "samples": receipt.stream.samples,
        "emitted_rows": receipt.stream.emitted_rows,
        "balance_keys": receipt.stream.balance_keys,
    });
    json!({
        "generation": &receipt.generation,
        "root_revision": receipt.root_revision,
        "stream": stream,
        "scanned_journals": receipt.scanned_journals,
        "excluded_journals": receipt.excluded_journals,
        "issue_evidence_complete": receipt.issue_evidence_complete,
    })
}

pub(super) fn quantities_json(quantities: BalanceQuantities) -> Value {
    json!({
        "movement": {
            "debit": lots::json::amount_json(quantities.movement_debits()),
            "credit": lots::json::amount_json(quantities.movement_credits()),
        },
        "opening": quantities.opening().map(net_json),
        "observed_net": net_json(quantities.observed_net()),
    })
}

pub(super) fn net_json(net: NetBalance) -> Value {
    json!({
        "side": net.side().map(EntrySide::as_str),
        "amount": lots::json::amount_json(net.amount()),
    })
}

pub(super) fn asset_json(asset: &AssetMetadata) -> Value {
    json!({
        "id": asset.id().to_string(),
        "code": asset.code(),
        "unit": asset.unit(),
        "precision": asset.precision(),
    })
}

pub(super) fn origin_json(origin: &BalanceOrigin) -> Value {
    match origin {
        BalanceOrigin::Inception => json!({ "kind": "inception" }),
        BalanceOrigin::Opening { reference, as_of } => json!({
            "kind": "opening",
            "reference": reference.as_str(),
            "as_of": as_of.to_rfc3339(),
        }),
        BalanceOrigin::Unknown | _ => json!({ "kind": "unknown" }),
    }
}
