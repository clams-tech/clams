#![doc = "JSON presentation of standalone income statements with transaction-time fiat totals and optional period buckets."]

use std::collections::BTreeMap;

use clams_chart::ChartOfAccounts;
use clams_ledger::{AccountId, Amount, AssetId, Decimal};
use clams_rates::FiatCode;
use clams_reports::AssetMetadata;
use serde_json::{Map, Value, json};

use super::{AccountTotals, FiatBucket, IncomeStatementData, NetworkStatement, StatementTotals};
use crate::report::fiat::format_signed_fiat;
use crate::storage::CliResult;

pub(super) fn receipt(data: &IncomeStatementData) -> CliResult<Value> {
    let mut networks = Vec::with_capacity(data.networks.len());
    let mut next_command: Option<String> = None;
    for network in &data.networks {
        if next_command.is_none() {
            next_command = first_next_command(&network.totals, &data.fiats);
        }
        networks.push(network_json(network, data)?);
    }
    Ok(json!({
        "schema": "clams.income-statement.v1",
        "range": {
            "from": data.from.map(clams_ledger::Timestamp::to_rfc3339),
            "to": data.to.map(clams_ledger::Timestamp::to_rfc3339),
            "from_inclusive": true,
            "to_exclusive": true,
        },
        "interval": data.interval,
        "timezone": data.timezone.to_string(),
        "fiats": data.fiats.iter().map(FiatCode::as_str).collect::<Vec<_>>(),
        "networks": networks,
        "provenance": {
            "generation": data.generation,
            "root_revision": data.root_revision,
            "scanned_journals": data.scanned_journals,
        },
        "next_command": next_command,
    }))
}

fn network_json(network: &NetworkStatement, data: &IncomeStatementData) -> CliResult<Value> {
    let mut map = statement_fields(&network.totals, &data.chart, &data.assets, &data.fiats)?;
    map.insert("network".to_owned(), json!(network.network));
    if !network.periods.is_empty() {
        let mut periods = Vec::with_capacity(network.periods.len());
        for period in &network.periods {
            let mut p = statement_fields(&period.totals, &data.chart, &data.assets, &data.fiats)?;
            p.insert("from".to_owned(), json!(period.from.to_rfc3339()));
            p.insert("to".to_owned(), json!(period.to.to_rfc3339()));
            periods.push(Value::Object(p));
        }
        map.insert("periods".to_owned(), Value::Array(periods));
    }
    Ok(Value::Object(map))
}

fn statement_fields(
    totals: &StatementTotals,
    chart: &ChartOfAccounts,
    assets: &BTreeMap<AssetId, AssetMetadata>,
    fiats: &[FiatCode],
) -> CliResult<Map<String, Value>> {
    let income = account_rows(&totals.income, chart, assets, fiats)?;
    let expenses = account_rows(&totals.expenses, chart, assets, fiats)?;
    let native_summary = native_totals_json(
        &totals.total_income_native,
        &totals.total_expenses_native,
        assets,
    )?;
    let mut map = Map::new();
    map.insert("income".to_owned(), Value::Array(income));
    map.insert("expenses".to_owned(), Value::Array(expenses));
    map.insert("totals_by_asset".to_owned(), Value::Array(native_summary));
    if !fiats.is_empty() {
        map.insert(
            "fiat_summary".to_owned(),
            Value::Object(fiat_summary_json(
                &totals.total_income_fiat,
                &totals.total_expenses_fiat,
                fiats,
            )?),
        );
    }
    Ok(map)
}

fn account_rows(
    accounts: &BTreeMap<AccountId, AccountTotals>,
    chart: &ChartOfAccounts,
    assets: &BTreeMap<AssetId, AssetMetadata>,
    fiats: &[FiatCode],
) -> CliResult<Vec<Value>> {
    let mut ordered: Vec<(String, &AccountId, &AccountTotals)> = accounts
        .iter()
        .map(|(account_id, totals)| {
            let key = chart.get(*account_id).map_or_else(
                || account_id.to_string(),
                |acct| acct.key().as_str().to_owned(),
            );
            (key, account_id, totals)
        })
        .collect();
    ordered.sort_by(|a, b| a.0.cmp(&b.0));
    let mut rows = Vec::with_capacity(ordered.len());
    for (key, account_id, totals) in ordered {
        let (label, parent_id) = chart.get(*account_id).map_or_else(
            || (account_id.to_string(), None),
            |acct| {
                (
                    acct.label().as_str().to_owned(),
                    acct.parent_id().map(|id| id.to_string()),
                )
            },
        );
        let native = totals
            .native_by_asset
            .iter()
            .map(|(asset_id, value)| native_amount_json(*asset_id, *value, assets))
            .collect::<CliResult<Vec<_>>>()?;
        let mut entry = Map::from_iter([
            ("account_id".to_owned(), json!(account_id.to_string())),
            ("account_key".to_owned(), json!(key)),
            ("account_label".to_owned(), json!(label)),
            ("parent_id".to_owned(), json!(parent_id)),
            ("posting_count".to_owned(), json!(totals.posting_count)),
            ("native_amounts".to_owned(), Value::Array(native)),
        ]);
        if !fiats.is_empty() {
            let mut fiat_map = Map::new();
            for fiat in fiats {
                let code = fiat.as_str();
                let bucket = totals.fiat.get(code).cloned().unwrap_or_default();
                fiat_map.insert(code.to_owned(), bucket_json(code, &bucket)?);
            }
            entry.insert("fiat_valuations".to_owned(), Value::Object(fiat_map));
        }
        rows.push(Value::Object(entry));
    }
    Ok(rows)
}

fn native_totals_json(
    income: &BTreeMap<AssetId, Decimal>,
    expenses: &BTreeMap<AssetId, Decimal>,
    assets: &BTreeMap<AssetId, AssetMetadata>,
) -> CliResult<Vec<Value>> {
    let mut ids: Vec<AssetId> = income.keys().chain(expenses.keys()).copied().collect();
    ids.sort();
    ids.dedup();
    let mut out = Vec::with_capacity(ids.len());
    for id in ids {
        let inc = income.get(&id).copied().unwrap_or(Decimal::ZERO);
        let exp = expenses.get(&id).copied().unwrap_or(Decimal::ZERO);
        let net = inc
            .checked_sub(exp)
            .ok_or("net income native calculation overflow")?;
        let precision = assets.get(&id).map_or(8, AssetMetadata::precision);
        out.push(json!({
            "asset_id": id.to_string(),
            "asset_code": assets.get(&id).map(AssetMetadata::code),
            "unit": assets.get(&id).map(AssetMetadata::unit),
            "precision": precision,
            "income": format_signed_native(inc, precision)?,
            "expenses": format_signed_native(exp, precision)?,
            "net_income": format_signed_native(net, precision)?,
        }));
    }
    Ok(out)
}

fn fiat_summary_json(
    income: &BTreeMap<String, FiatBucket>,
    expenses: &BTreeMap<String, FiatBucket>,
    fiats: &[FiatCode],
) -> CliResult<Map<String, Value>> {
    let mut out = Map::new();
    for fiat in fiats {
        let code = fiat.as_str();
        let inc = income.get(code).cloned().unwrap_or_default();
        let exp = expenses.get(code).cloned().unwrap_or_default();
        let net = inc
            .total
            .checked_sub(exp.total)
            .ok_or("net income fiat calculation overflow")?;
        let unpriced = inc.unpriced_postings.saturating_add(exp.unpriced_postings);
        let status = if unpriced == 0 {
            "complete"
        } else if inc.priced_postings.saturating_add(exp.priced_postings) > 0 {
            "partial"
        } else {
            inc.missing_rate_status
                .or(exp.missing_rate_status)
                .unwrap_or("unpriced")
        };
        out.insert(
            code.to_owned(),
            json!({
                "fiat": code,
                "status": status,
                "income": format_signed_fiat(inc.total)?,
                "expenses": format_signed_fiat(exp.total)?,
                "net_income": format_signed_fiat(net)?,
                "precision": 2,
                "priced_postings": inc.priced_postings.saturating_add(exp.priced_postings),
                "unpriced_postings": unpriced,
                "next_command": inc.next_command.or(exp.next_command),
            }),
        );
    }
    Ok(out)
}

fn bucket_json(code: &str, bucket: &FiatBucket) -> CliResult<Value> {
    Ok(json!({
        "fiat": code,
        "status": bucket.status(),
        "value": format_signed_fiat(bucket.total)?,
        "precision": 2,
        "priced_postings": bucket.priced_postings,
        "unpriced_postings": bucket.unpriced_postings,
        "next_command": bucket.next_command,
    }))
}

fn native_amount_json(
    asset_id: AssetId,
    value: Decimal,
    assets: &BTreeMap<AssetId, AssetMetadata>,
) -> CliResult<Value> {
    let precision = assets.get(&asset_id).map_or(8, AssetMetadata::precision);
    Ok(json!({
        "asset_id": asset_id.to_string(),
        "asset_code": assets.get(&asset_id).map(AssetMetadata::code),
        "unit": assets.get(&asset_id).map(AssetMetadata::unit),
        "value": format_signed_native(value, precision)?,
        "precision": precision,
    }))
}

pub(super) fn format_signed_native(value: Decimal, precision: u8) -> CliResult<String> {
    let abs = Amount::new(value.abs(), precision)?;
    if value.is_sign_negative() && !value.is_zero() {
        Ok(format!("-{abs}"))
    } else {
        Ok(abs.to_string())
    }
}

fn first_next_command(totals: &StatementTotals, fiats: &[FiatCode]) -> Option<String> {
    for fiat in fiats {
        let code = fiat.as_str();
        if let Some(cmd) = totals
            .total_income_fiat
            .get(code)
            .and_then(|b| b.next_command.clone())
        {
            return Some(cmd);
        }
        if let Some(cmd) = totals
            .total_expenses_fiat
            .get(code)
            .and_then(|b| b.next_command.clone())
        {
            return Some(cmd);
        }
    }
    None
}
