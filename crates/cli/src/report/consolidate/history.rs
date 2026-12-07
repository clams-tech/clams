#![doc = "Consolidated multi-network time-series rollups and per-sample totals for balance history."]

use std::collections::{BTreeMap, BTreeSet};

use clams_chart::{AccountKind, NormalBalance};
use clams_engine::{EngineRead, balance_history::BalanceHistoryReceipt};
use clams_ledger::{Decimal, Timestamp};
use clams_rates::FiatCode;
use clams_reports::{
    balance_history::BalanceHistorySample,
    document::{Block, Section},
};
use serde_json::{Map, Value, json};

use super::{
    NetworkTier, add_decimal, asset_rows_json, merge_status, signed_decimal_text, tier_of,
};
use crate::{
    args::report::BtcDisplayUnit,
    report::{
        document::{section, table},
        fiat::{FiatPricer, is_bitcoin_code, signed_net},
        pagination::PageWindow,
    },
    storage::CliResult,
};

#[derive(Default)]
struct SampleAssetTotals {
    btc_sat: Decimal,
    assets: BTreeMap<(String, String, u8), Decimal>,
    by_connection: BTreeMap<(String, String, String, String, u8), Decimal>,
}

#[doc = "Computes the compact per-sample `totals` JSON object (owned asset totals, fiat valuations and optional per-connection totals excluding clearing accounts)."]
pub(in crate::report) fn sample_totals_json(
    read: &EngineRead<'_>,
    pricer: &mut FiatPricer,
    sample: &BalanceHistorySample,
    fiats: &[FiatCode],
) -> CliResult<Value> {
    let totals = collect_sample_totals(sample)?;
    let items: Vec<(Option<&str>, Decimal)> = totals
        .assets
        .iter()
        .map(|((code, _, _), val)| (Some(code.as_str()), *val))
        .collect();
    let mut map = Map::from_iter([
        ("assets".to_owned(), json!(asset_rows_json(&totals.assets)?)),
        (
            "btc_total".to_owned(),
            json!({
                "value": signed_decimal_text(totals.btc_sat, 3)?,
                "unit": "sat",
                "precision": 3,
            }),
        ),
    ]);
    if !fiats.is_empty() {
        let valued = pricer.value_items(read, fiats, sample.as_of(), &items, None)?;
        map.insert("fiat_valuations".to_owned(), Value::Object(valued));
    }
    if !totals.by_connection.is_empty() {
        let mut conn_rows = Vec::with_capacity(totals.by_connection.len());
        for ((conn_id, conn_label, code, unit, precision), qty) in &totals.by_connection {
            if qty.is_zero() {
                continue;
            }
            let mut row = Map::from_iter([
                ("connection_id".to_owned(), json!(conn_id)),
                ("connection_label".to_owned(), json!(conn_label)),
                ("asset_code".to_owned(), json!(code)),
                ("unit".to_owned(), json!(unit)),
                (
                    "value".to_owned(),
                    json!(signed_decimal_text(*qty, *precision)?),
                ),
                ("precision".to_owned(), json!(precision)),
            ]);
            if !fiats.is_empty() {
                let valued = pricer.value_items(
                    read,
                    fiats,
                    sample.as_of(),
                    &[(Some(code.as_str()), *qty)],
                    None,
                )?;
                row.insert("fiat_valuations".to_owned(), Value::Object(valued));
            }
            conn_rows.push(Value::Object(row));
        }
        map.insert("by_connection".to_owned(), Value::Array(conn_rows));
    }
    Ok(Value::Object(map))
}

#[derive(Default)]
struct TierSample {
    status: &'static str,
    btc_sat: Decimal,
    assets: BTreeMap<(String, String, u8), Decimal>,
}

#[derive(Default)]
struct TierHistory {
    networks: BTreeSet<String>,
    samples: BTreeMap<Timestamp, TierSample>,
}

#[doc = "Builds consolidated per-tier time-series JSON for `balance-history --consolidate`, summing compatible networks (e.g. bitcoin + liquid) at each sample timestamp."]
pub(in crate::report) fn balance_history_json(
    read: &EngineRead<'_>,
    receipt: &BalanceHistoryReceipt,
    fiats: &[FiatCode],
    window: PageWindow,
) -> CliResult<Vec<Value>> {
    let tiers = collect_tier_histories(receipt, Some(window))?;
    let mut pricer = FiatPricer::default();
    let mut out = Vec::with_capacity(tiers.len());
    for (tier, data) in tiers {
        let mut samples = Vec::with_capacity(data.samples.len());
        for (as_of, point) in data.samples {
            let items: Vec<(Option<&str>, Decimal)> = point
                .assets
                .iter()
                .map(|((code, _, _), val)| (Some(code.as_str()), *val))
                .collect();
            let mut entry = Map::from_iter([
                ("as_of".to_owned(), json!(as_of.to_rfc3339())),
                ("status".to_owned(), json!(point.status)),
                (
                    "btc_total".to_owned(),
                    json!({
                        "value": signed_decimal_text(point.btc_sat, 3)?,
                        "unit": "sat",
                        "precision": 3,
                    }),
                ),
                ("assets".to_owned(), json!(asset_rows_json(&point.assets)?)),
            ]);
            if !fiats.is_empty() {
                let valued = pricer.value_items(read, fiats, as_of, &items, None)?;
                entry.insert("fiat_valuations".to_owned(), Value::Object(valued));
            }
            samples.push(Value::Object(entry));
        }
        out.push(json!({
            "tier": tier.as_str(),
            "networks": data.networks.into_iter().collect::<Vec<_>>(),
            "samples": samples,
        }));
    }
    Ok(out)
}

#[doc = "Builds consolidated human-readable balance-history sections when `--consolidate` is enabled."]
pub(in crate::report) fn balance_history_sections(
    read: &EngineRead<'_>,
    receipt: &BalanceHistoryReceipt,
    fiats: &[FiatCode],
    zone: clams_ledger::Zone,
    btc_unit: BtcDisplayUnit,
) -> CliResult<Vec<Section>> {
    let tiers = collect_tier_histories(receipt, None)?;
    let mut pricer = FiatPricer::default();
    let mut sections = Vec::with_capacity(tiers.len());
    for (tier, data) in tiers {
        let nets: Vec<String> = data.networks.into_iter().collect();
        let mut headings: Vec<String> = vec![
            "As of".to_owned(),
            format!("BTC + L-BTC ({})", crate::display::btc_unit_label(btc_unit)),
        ];
        for fiat in fiats {
            headings.push(fiat.as_str().to_owned());
        }
        let heading_refs: Vec<&str> = headings.iter().map(String::as_str).collect();
        let mut rows = Vec::with_capacity(data.samples.len());
        for (as_of, point) in data.samples {
            let items: Vec<(Option<&str>, Decimal)> = point
                .assets
                .iter()
                .map(|((code, _, _), val)| (Some(code.as_str()), *val))
                .collect();
            let btc_text = super::format_signed_unit(point.btc_sat, "sat", 3, btc_unit)?;
            let mut cells = vec![crate::display::zoned_wall(as_of, zone), btc_text];
            if !fiats.is_empty() {
                let valued = pricer.value_items(read, fiats, as_of, &items, None)?;
                for fiat in fiats {
                    let cell = valued
                        .get(fiat.as_str())
                        .and_then(|v| v.get("value"))
                        .and_then(Value::as_str)
                        .map_or_else(|| "-".to_owned(), str::to_owned);
                    cells.push(cell);
                }
            }
            rows.push(cells);
        }
        let blocks = vec![
            Block::Paragraph(format!("Networks: {}", nets.join(", "))),
            table(&heading_refs, rows),
        ];
        sections.push(section(format!("Consolidated ({})", tier.as_str()), blocks));
    }
    Ok(sections)
}

fn collect_tier_histories(
    receipt: &BalanceHistoryReceipt,
    window: Option<PageWindow>,
) -> CliResult<BTreeMap<NetworkTier, TierHistory>> {
    let mut tiers = BTreeMap::<NetworkTier, TierHistory>::new();
    for network in &receipt.networks {
        let tier = tier_of(&network.network);
        let entry = tiers.entry(tier).or_default();
        entry.networks.insert(network.network.clone());
        let samples = match window {
            Some(win) => win.slice(&network.samples),
            None => network.samples.as_slice(),
        };
        for sample in samples {
            let sample_totals = collect_sample_totals(sample)?;
            let point = entry
                .samples
                .entry(sample.as_of())
                .or_insert_with(|| TierSample {
                    status: "complete",
                    ..TierSample::default()
                });
            point.status = merge_status(point.status, sample.status().as_str());
            add_decimal(&mut point.btc_sat, sample_totals.btc_sat)?;
            for (key, val) in sample_totals.assets {
                add_decimal(point.assets.entry(key).or_insert(Decimal::ZERO), val)?;
            }
        }
    }
    Ok(tiers)
}

fn collect_sample_totals(sample: &BalanceHistorySample) -> CliResult<SampleAssetTotals> {
    let mut totals = SampleAssetTotals::default();
    for account_row in sample.accounts() {
        let account = account_row.account();
        if account.kind() != AccountKind::Asset {
            continue;
        }
        let key = account.key().as_str();
        if account.parent_id().is_none() {
            for asset_row in account_row.assets() {
                let asset = asset_row.asset();
                let signed = signed_net(asset_row.subtree().observed_net(), NormalBalance::Debit)?;
                let asset_key = (
                    asset.code().to_owned(),
                    asset.unit().to_owned(),
                    asset_row.subtree().observed_net().amount().precision(),
                );
                add_decimal(
                    totals.assets.entry(asset_key).or_insert(Decimal::ZERO),
                    signed,
                )?;
                if is_bitcoin_code(asset.code()) {
                    add_decimal(&mut totals.btc_sat, signed)?;
                }
            }
        }
        if key.starts_with("assets.clearing") {
            continue;
        }
        for asset_row in account_row.assets() {
            let asset = asset_row.asset();
            for conn in asset_row.connections() {
                let signed =
                    signed_net(conn.quantities().observed_net(), account.normal_balance())?;
                let conn_key = (
                    conn.connection().id().to_string(),
                    conn.connection().label().to_owned(),
                    asset.code().to_owned(),
                    asset.unit().to_owned(),
                    conn.quantities().observed_net().amount().precision(),
                );
                add_decimal(
                    totals
                        .by_connection
                        .entry(conn_key)
                        .or_insert(Decimal::ZERO),
                    signed,
                )?;
            }
        }
    }
    Ok(totals)
}
