#![doc = "Environment-tier classification and cross-network consolidation helpers for balances and reports."]

pub(crate) mod history;

use std::collections::{BTreeMap, BTreeSet};

use clams_chart::NormalBalance;
use clams_engine::{EngineRead, balance_sheet::BalanceSheetReceipt};
use clams_ledger::{Amount, Decimal, Timestamp};
use clams_rates::FiatCode;
use clams_reports::document::{Block, Section};
use serde_json::{Map, Value, json};

use super::fiat::{FiatPricer, is_bitcoin_code, signed_net};
use crate::args::report::BtcDisplayUnit;
use crate::display::{amount, sat_amount};
use crate::report::document::{section, table};
use crate::storage::CliResult;

#[doc = "Compatible network environment tier that may be consolidated without mixing mainnet and test coins."]
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum NetworkTier {
    Mainnet,
    Testnet,
    Regtest,
}

impl NetworkTier {
    #[doc = "Stable lowercase JSON and display name for this environment tier."]
    #[must_use]
    pub(crate) const fn as_str(self) -> &'static str {
        match self {
            Self::Mainnet => "mainnet",
            Self::Testnet => "testnet",
            Self::Regtest => "regtest",
        }
    }
}

#[doc = "Classifies a report network label into its compatible environment tier."]
#[must_use]
pub(crate) fn tier_of(network: &str) -> NetworkTier {
    match network {
        "bitcoin" | "liquid" | "unscoped" => NetworkTier::Mainnet,
        "testnet" | "testnet4" | "signet" | "liquid-testnet" => NetworkTier::Testnet,
        _ => NetworkTier::Regtest,
    }
}

#[doc = "Worst-case status across consolidated networks (`unknown` > `partial` > `complete`)."]
#[must_use]
pub(crate) fn merge_status(left: &'static str, right: &'static str) -> &'static str {
    match (left, right) {
        ("unknown", _) | (_, "unknown") => "unknown",
        ("partial", _) | (_, "partial") => "partial",
        _ => "complete",
    }
}

#[derive(Default)]
struct TierTotals {
    networks: BTreeSet<String>,
    status: &'static str,
    as_of: Option<Timestamp>,
    btc_sat: Decimal,
    assets: BTreeMap<(String, String, u8), Decimal>,
    liabilities: BTreeMap<(String, String, u8), Decimal>,
    equity: BTreeMap<(String, String, u8), Decimal>,
}

#[doc = "Builds consolidated balance-sheet tier rollups as JSON, combining compatible networks (e.g. bitcoin + liquid)."]
pub(crate) fn balance_sheet_json(
    read: &EngineRead<'_>,
    receipt: &BalanceSheetReceipt,
    fiats: &[FiatCode],
) -> CliResult<Vec<Value>> {
    let tiers = collect_balance_sheet_tiers(receipt)?;
    let mut pricer = FiatPricer::default();
    let mut out = Vec::with_capacity(tiers.len());
    for (tier, data) in tiers {
        let as_of = data.as_of.unwrap_or_else(crate::display::now_timestamp);
        let asset_items: Vec<(Option<&str>, Decimal)> = data
            .assets
            .iter()
            .map(|((code, _, _), val)| (Some(code.as_str()), *val))
            .collect();
        let liability_items: Vec<(Option<&str>, Decimal)> = data
            .liabilities
            .iter()
            .map(|((code, _, _), val)| (Some(code.as_str()), *val))
            .collect();
        let mut entry = Map::from_iter([
            ("tier".to_owned(), json!(tier.as_str())),
            (
                "networks".to_owned(),
                json!(data.networks.into_iter().collect::<Vec<_>>()),
            ),
            ("as_of".to_owned(), json!(as_of.to_rfc3339())),
            ("status".to_owned(), json!(data.status)),
            (
                "btc_total".to_owned(),
                json!({
                    "value": signed_decimal_text(data.btc_sat, 3)?,
                    "unit": "sat",
                    "precision": 3,
                }),
            ),
            ("assets".to_owned(), json!(asset_rows_json(&data.assets)?)),
            (
                "liabilities".to_owned(),
                json!(asset_rows_json(&data.liabilities)?),
            ),
            ("equity".to_owned(), json!(asset_rows_json(&data.equity)?)),
        ]);
        if !fiats.is_empty() {
            let mut fiat_map = Map::new();
            let assets_fiat = pricer.value_items(read, fiats, as_of, &asset_items, None)?;
            let liab_fiat = pricer.value_items(read, fiats, as_of, &liability_items, None)?;
            for fiat in fiats {
                let code = fiat.as_str();
                fiat_map.insert(
                    code.to_owned(),
                    json!({
                        "assets": assets_fiat.get(code).cloned().unwrap_or(Value::Null),
                        "liabilities": liab_fiat.get(code).cloned().unwrap_or(Value::Null),
                    }),
                );
            }
            entry.insert("fiat_valuations".to_owned(), Value::Object(fiat_map));
        }
        out.push(Value::Object(entry));
    }
    Ok(out)
}

#[doc = "Builds consolidated human-readable balance-sheet sections when `--consolidate` is enabled."]
pub(crate) fn balance_sheet_sections(
    read: &EngineRead<'_>,
    receipt: &BalanceSheetReceipt,
    fiats: &[FiatCode],
    btc_unit: BtcDisplayUnit,
) -> CliResult<Vec<Section>> {
    let tiers = collect_balance_sheet_tiers(receipt)?;
    let mut pricer = FiatPricer::default();
    let mut sections = Vec::with_capacity(tiers.len());
    for (tier, data) in tiers {
        let as_of = data.as_of.unwrap_or_else(crate::display::now_timestamp);
        let nets: Vec<String> = data.networks.into_iter().collect();
        let mut rows = Vec::new();
        if !data.btc_sat.is_zero() {
            let btc_val = format_signed_unit(data.btc_sat, "sat", 3, btc_unit)?;
            rows.push(vec!["BTC + L-BTC".to_owned(), btc_val, String::new()]);
        }
        for ((code, unit, precision), val) in &data.assets {
            let formatted = format_signed_unit(*val, unit, *precision, btc_unit)?;
            let fiat_text = format_fiat_summary(read, &mut pricer, fiats, as_of, code, *val)?;
            rows.push(vec![code.clone(), formatted, fiat_text]);
        }
        let blocks = vec![
            Block::Paragraph(format!(
                "Networks: {} · Status: {}",
                nets.join(", "),
                data.status
            )),
            table(&["Asset", "Total Assets", "Fiat"], rows),
        ];
        sections.push(section(format!("Consolidated ({})", tier.as_str()), blocks));
    }
    Ok(sections)
}

fn collect_balance_sheet_tiers(
    receipt: &BalanceSheetReceipt,
) -> CliResult<BTreeMap<NetworkTier, TierTotals>> {
    let mut tiers = BTreeMap::<NetworkTier, TierTotals>::new();
    for section in &receipt.networks {
        let tier = tier_of(&section.network);
        let entry = tiers.entry(tier).or_insert_with(|| TierTotals {
            status: "complete",
            ..TierTotals::default()
        });
        entry.networks.insert(section.network.clone());
        let status = super::balance_status(section.report.account_balances().status());
        entry.status = merge_status(entry.status, status);
        entry.as_of = Some(section.report.account_balances().as_of());
        for total in section.report.totals() {
            let asset = total.asset();
            let key = (
                asset.code().to_owned(),
                asset.unit().to_owned(),
                total.assets().amount().precision(),
            );
            let assets_signed = signed_net(total.assets(), NormalBalance::Debit)?;
            let liab_signed = signed_net(total.liabilities(), NormalBalance::Credit)?;
            let eq_signed = signed_net(total.total_equity(), NormalBalance::Credit)?;
            add_decimal(
                entry.assets.entry(key.clone()).or_insert(Decimal::ZERO),
                assets_signed,
            )?;
            add_decimal(
                entry
                    .liabilities
                    .entry(key.clone())
                    .or_insert(Decimal::ZERO),
                liab_signed,
            )?;
            add_decimal(entry.equity.entry(key).or_insert(Decimal::ZERO), eq_signed)?;
            if is_bitcoin_code(asset.code()) {
                add_decimal(&mut entry.btc_sat, assets_signed)?;
            }
        }
    }
    Ok(tiers)
}

fn add_decimal(slot: &mut Decimal, delta: Decimal) -> CliResult<()> {
    *slot = slot
        .checked_add(delta)
        .ok_or("consolidated balance sum overflow")?;
    Ok(())
}

fn asset_rows_json(map: &BTreeMap<(String, String, u8), Decimal>) -> CliResult<Vec<Value>> {
    map.iter()
        .map(|((code, unit, precision), value)| {
            Ok(json!({
                "code": code,
                "unit": unit,
                "value": signed_decimal_text(*value, *precision)?,
                "precision": precision,
            }))
        })
        .collect()
}

pub(crate) fn signed_decimal_text(value: Decimal, precision: u8) -> CliResult<String> {
    let abs = Amount::new(value.abs(), precision)?;
    if value.is_sign_negative() && !value.is_zero() {
        Ok(format!("-{abs}"))
    } else {
        Ok(abs.to_string())
    }
}

pub(crate) fn format_signed_unit(
    value: Decimal,
    unit: &str,
    precision: u8,
    btc_unit: BtcDisplayUnit,
) -> CliResult<String> {
    let abs = Amount::new(value.abs(), precision)?;
    let formatted = if unit == "sat" && precision == 3 {
        sat_amount(abs, btc_unit)
    } else {
        format!("{} {unit}", amount(abs))
    };
    if value.is_sign_negative() && !value.is_zero() {
        Ok(format!("-{formatted}"))
    } else {
        Ok(formatted)
    }
}

fn format_fiat_summary(
    read: &EngineRead<'_>,
    pricer: &mut FiatPricer,
    fiats: &[FiatCode],
    at: Timestamp,
    code: &str,
    value: Decimal,
) -> CliResult<String> {
    let mut parts = Vec::new();
    for fiat in fiats {
        if let Some(val) = pricer.value_asset(read, fiat, at, Some(code), value, None)?
            && let Some(text) = val.formatted_value()?
        {
            parts.push(format!("{text} {}", fiat.as_str()));
        }
    }
    Ok(parts.join(", "))
}

#[doc = "Rolls up generic JSON network objects (with a `network` string field) by environment tier for reports."]
pub(crate) fn summarize_network_entries(networks: &[Value]) -> Vec<Value> {
    let mut grouped = BTreeMap::<NetworkTier, Vec<String>>::new();
    for item in networks {
        if let Some(name) = item.get("network").and_then(Value::as_str) {
            grouped
                .entry(tier_of(name))
                .or_default()
                .push(name.to_owned());
        }
    }
    grouped
        .into_iter()
        .map(|(tier, names)| {
            json!({
                "tier": tier.as_str(),
                "networks": names,
            })
        })
        .collect()
}
